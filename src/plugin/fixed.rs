//! Buttons, levers and torches of plugins' own (`Shape::is_fixed`): how they are drawn on both
//! editions, and what a Bedrock player points at.
//!
//! To the game buttons and levers are vanilla's, and a torch is both of vanilla's in one: it stands
//! on the ground or leans from a wall (`Turn::Standing`). A Java client is shown something else that
//! is about as large (`data::java_blocks`), and its pack has the game's own models with the block's
//! pictures, which are laid out as the game's. A Bedrock client gets a geometry for each form on the
//! ground, on a wall and on a ceiling, which it only has to turn about the vertical: in which order
//! it turns a block about two lines is nowhere said.

use super::models::{Element, Face, FaceTex};
use crate::data::blocks::{Shape, Turn};
use crate::data::java_blocks::turned_on;
use crate::skin::image::Image;

/// The name of a lever's foot among the pictures of its geometry on Bedrock.
pub const FOOT: &str = "foot";

/// What one has the form of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    Button { pressed: bool },
    Lever { on: bool },
    Torch { leans: bool },
}

/// How one is fixed in one of its states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pose {
    pub form: Form,
    /// How often it is turned over from how it lies on the ground: once for a wall, twice for a
    /// ceiling. (A torch that leans is made so.)
    pub over: u32,
    /// How many quarter turns it is turned after that, clockwise from above.
    pub turns: u32,
}

/// A box between two corners, in sixteenths of a block.
type Box3 = ([f32; 3], [f32; 3]);

/// How one is fixed in one of its states: by the place among them for a button or a lever, and
/// by the way it faces for a torch. None for other blocks.
pub fn pose(shape: Shape, way: usize) -> Option<Pose> {
    if shape == Shape::Torch {
        let facing = Turn::Standing.property().map_or("up", |(_, values, _)| values[way]);
        let turns = turned_on("floor", facing).1 / 90;
        return Some(Pose { form: Form::Torch { leans: facing != "up" }, over: 0, turns });
    }
    let on = shape.says(way, "powered") == "true";
    let form = match shape {
        Shape::Button(_) => Form::Button { pressed: on },
        Shape::Lever => Form::Lever { on },
        _ => return None,
    };
    let (x, y) = turned_on(shape.says(way, "face"), shape.says(way, "facing"));
    Some(Pose { form, over: x / 90, turns: y / 90 })
}

/// The states of a button or a lever, the one that lies on the ground as it was made first.
pub fn states(shape: Shape) -> Vec<usize> {
    let count: usize = shape.properties().unwrap_or_default().iter().map(|(_, values)| values.len()).product();
    let mut states: Vec<usize> = (0..count).collect();
    let made = Pose { form: if shape == Shape::Lever { Form::Lever { on: false } } else { Form::Button { pressed: false } }, over: 0, turns: 0 };
    states.sort_by_key(|&s| pose(shape, s) != Some(made));
    states
}

/// A point turned over about the line from west to east through the middle of the block: what is on
/// top goes to the north.
fn turned_over([x, y, z]: [f32; 3], times: u32) -> [f32; 3] {
    (0..times).fold([x, y, z], |[x, y, z], _| [x, z, 16.0 - y])
}

impl Pose {
    /// The box one points at, before it is turned about the vertical.
    pub fn pointed(self) -> Box3 {
        let (from, to) = match self.form {
            Form::Button { pressed } => ([5.0, 0.0, 6.0], [11.0, if pressed { 1.0 } else { 2.0 }, 10.0]),
            Form::Lever { .. } => ([5.0, 0.0, 4.0], [11.0, 6.0, 12.0]),
            Form::Torch { leans: false } => ([6.0, 0.0, 6.0], [10.0, 10.0, 10.0]),
            Form::Torch { leans: true } => ([5.5, 3.0, 11.0], [10.5, 13.0, 16.0]),
        };
        let (a, b) = (turned_over(from, self.over), turned_over(to, self.over));
        ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])))
    }

    /// Its boxes with the pictures on them (0 is the block's, 1 the one of a lever's foot), as in the
    /// game's own models, before it is turned about the vertical.
    pub fn elements(self) -> Vec<Element> {
        // One that is turned over is its boxes turned about a point each: so their pictures lie as
        // they do on the ground.
        let over = |mut e: Element| {
            if self.over > 0 {
                let (axis, angle, point) = e.rotation.unwrap_or((0, 0.0, [8.0; 3]));
                let there = turned_over(point, self.over);
                let moved = |at: [f32; 3]| [0, 1, 2].map(|i| at[i] + there[i] - point[i]);
                (e.from, e.to) = (moved(e.from), moved(e.to));
                e.rotation = Some((axis, angle - 90.0 * self.over as f32, there));
            }
            e
        };
        self.form.elements().into_iter().map(over).collect()
    }

    /// The name of its geometry on Bedrock and that of the file (with one `_`, as `doors` has it).
    pub fn geometry(self) -> String {
        let form = match self.form {
            Form::Button { pressed: false } => "button",
            Form::Button { pressed: true } => "buttonpressed",
            Form::Lever { on: false } => "lever",
            Form::Lever { on: true } => "leveron",
            Form::Torch { leans: false } => "torch",
            Form::Torch { leans: true } => "torchleaning",
        };
        format!("flint_{form}{}", ["", "wall", "ceiling"][self.over as usize % 3])
    }
}

/// A box with a part of a picture on its four sides, and others on its ends.
fn part((from, to): Box3, key: usize, [north, west]: [[f32; 4]; 2], [down, up]: [Option<[f32; 4]>; 2]) -> Element {
    let sides = [(Face::North, north), (Face::South, north), (Face::West, west), (Face::East, west)];
    let ends = [(Face::Down, down), (Face::Up, up)].into_iter().filter_map(|(face, uv)| Some((face, uv?)));
    let faces = sides.into_iter().chain(ends).map(|(face, uv)| (face, FaceTex { key, uv, rotation: 0 })).collect();
    Element { from, to, rotation: None, faces }
}

impl Form {
    fn elements(self) -> Vec<Element> {
        const STICK: [f32; 4] = [7.0, 6.0, 9.0, 16.0];
        const TIP: [f32; 4] = [7.0, 6.0, 9.0, 8.0];
        match self {
            Form::Button { pressed } => {
                // (The game has it a little higher than one pixel, so that it is not in the block.)
                let (high, low) = if pressed { (1.02, 15.0) } else { (2.0, 16.0) };
                let end = Some([5.0, 6.0, 11.0, 10.0]);
                vec![part(([5.0, 0.0, 6.0], [11.0, high, 10.0]), 0, [[5.0, 14.0, 11.0, low], [6.0, 14.0, 10.0, low]], [end, end])]
            }
            Form::Lever { on } => {
                let end = Some([5.0, 4.0, 11.0, 12.0]);
                let foot = part(([5.0, -0.02, 4.0], [11.0, 2.98, 12.0]), 1, [[5.0, 0.0, 11.0, 3.0], [4.0, 0.0, 12.0, 3.0]], [end, end]);
                let mut stick = part(([7.0, 1.0, 7.0], [9.0, 11.0, 9.0]), 0, [STICK; 2], [None, Some(TIP)]);
                stick.rotation = Some((0, if on { -45.0 } else { 45.0 }, [8.0, 1.0, 8.0]));
                vec![foot, stick]
            }
            Form::Torch { leans } => {
                let foot = Some([7.0, 13.0, 9.0, 15.0]);
                let mut stick = part(([7.0, 0.0, 7.0], [9.0, 10.0, 9.0]), 0, [STICK; 2], [foot, Some(TIP)]);
                if leans {
                    // (The game's own faces east. This one faces north, as all here do.)
                    (stick.from, stick.to) = ([7.0, 3.5, 15.0], [9.0, 13.5, 17.0]);
                    stick.rotation = Some((0, -22.5, [8.0, 3.5, 16.0]));
                }
                vec![stick]
            }
        }
    }
}

/// The boxes of the item of a button on Bedrock: the game's `button_inventory`. None for the others,
/// whose items are flat pictures.
pub fn item(shape: Shape) -> Option<Vec<Element>> {
    let end = Some([5.0, 6.0, 11.0, 10.0]);
    let button = part(([5.0, 6.0, 6.0], [11.0, 10.0, 10.0]), 0, [[5.0, 12.0, 11.0, 16.0], [6.0, 12.0, 10.0, 16.0]], [end, end]);
    matches!(shape, Shape::Button(_)).then(|| vec![button])
}

/// The name of its geometry, and that of the file.
pub const ITEM_GEOMETRY: &str = "flint_buttonitem";

/// The models one needs on Java: the folder the pack has each in, and the game's own that it takes
/// its form from. (The game's `lever` is one that is on.)
pub fn java_models(shape: Shape) -> &'static [(&'static str, &'static str)] {
    match shape {
        Shape::Button(_) => &[("", "button_inventory"), ("button/", "button"), ("button_pressed/", "button_pressed")],
        Shape::Lever => &[("lever/", "lever_on"), ("lever_on/", "lever")],
        Shape::Torch => &[("torch/", "template_torch"), ("torch_wall/", "template_torch_wall")],
        _ => &[],
    }
}

/// The names of the pictures in those models, and whether each is that of a lever's foot.
pub fn java_pictures(shape: Shape) -> &'static [(&'static str, bool)] {
    match shape {
        Shape::Button(_) => &[("texture", false)],
        Shape::Lever => &[("lever", false), ("base", true), ("particle", true)],
        _ => &[("torch", false)],
    }
}

/// The folder of the model one of its states has on Java, and how far that is turned (degrees
/// about x, then about y).
pub fn java_model(shape: Shape, way: usize) -> (&'static str, (u32, u32)) {
    let Some(pose) = pose(shape, way) else { return ("", (0, 0)) };
    let turned = (pose.over * 90, pose.turns * 90);
    match pose.form {
        Form::Button { pressed: false } => ("button/", turned),
        Form::Button { pressed: true } => ("button_pressed/", turned),
        Form::Lever { on: false } => ("lever/", turned),
        Form::Lever { on: true } => ("lever_on/", turned),
        Form::Torch { leans: false } => ("torch/", (0, 0)),
        // (The game's own faces east before it is turned.)
        Form::Torch { leans: true } => ("torch_wall/", (0, (turned.1 + 270) % 360)),
    }
}

/// The picture of the item of a lever that has none of its own: the stick on its foot, as in the
/// game's. That of a torch is the block's.
pub fn icon(shape: Shape, stick: &[u8], foot: &[u8]) -> Vec<u8> {
    let (Shape::Lever, Ok(stick_of), Ok(foot_of)) = (shape, Image::decode_png(stick), Image::decode_png(foot)) else { return stick.to_vec() };
    let k = (stick_of.w.max(foot_of.w) / 16).max(1);
    let mut icon = Image::new(16 * k, 16 * k);
    let mut put = |from: &Image, [x, y, w, h]: [u32; 4], [to_x, to_y]: [u32; 2]| {
        let of = (from.w / 16).max(1);
        icon.blit(from, [x * of, y * of, w * of, h * of], [to_x * k, to_y * k, w * k, h * k], false);
    };
    put(&stick_of, [7, 6, 2, 10], [7, 3]);
    put(&foot_of, [5, 0, 6, 3], [5, 13]);
    icon.encode_png()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::Clicks;

    const BUTTON: Shape = Shape::Button(Clicks::Wood);

    /// Where a point of one's boxes is once it is turned as its state says.
    fn placed(e: &Element, turns: u32, mut at: [f32; 3]) -> [f32; 3] {
        if let Some((axis, angle, o)) = e.rotation {
            let (sin, cos) = angle.to_radians().sin_cos();
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let (p, q) = (at[a] - o[a], at[b] - o[b]);
            (at[a], at[b]) = (o[a] + p * cos - q * sin, o[b] + p * sin + q * cos);
        }
        // (Clockwise from above: what is in the north goes to the east.)
        (0..turns).fold(at, |[x, y, z], _| [16.0 - z, y, x])
    }

    fn corners(e: &Element) -> [[f32; 3]; 8] {
        std::array::from_fn(|i| std::array::from_fn(|k| if i >> k & 1 == 1 { e.to[k] } else { e.from[k] }))
    }

    /// Every state is drawn on Bedrock where the game's own model is, turned as its `blockstates` turn
    /// it, and every one points at the box the game has for it.
    #[test]
    fn each_lies_as_the_games() {
        let reg = crate::data::blocks::registry();
        let bounds = |s: u16| crate::data::outlines::bounds(s, [0; 3]).unwrap().map(|v| v as f32 * 16.0);
        for (shape, like) in [(BUTTON, "oak_button"), (Shape::Lever, "lever")] {
            let block = reg.block(like).unwrap();
            assert_eq!(states(shape).len(), 24);
            for s in states(shape) {
                let (pose, theirs) = (pose(shape, s).unwrap(), bounds(block.base + s as u16));
                let (from, to) = pose.pointed();
                let e = Element { from, to, rotation: None, faces: Vec::new() };
                let all = corners(&e).map(|c| placed(&e, pose.turns, c));
                let ends = |i: usize| all.iter().fold((f32::MAX, f32::MIN), |(low, high), c| (low.min(c[i]), high.max(c[i])));
                assert_eq!([ends(0).0, ends(1).0, ends(2).0, ends(0).1, ends(1).1, ends(2).1], theirs, "{like} {s}");
                // The stick of a lever that is on leans the other way.
                let elements = pose.elements();
                let middle = |e: &Element| [0, 1, 2].map(|i| (e.from[i] + e.to[i]) / 2.0);
                let first = placed(&elements[0], pose.turns, middle(&elements[0]));
                assert!((0..3).all(|i| first[i] >= theirs[i] && first[i] <= theirs[i + 3]), "{like} {s}: {first:?} is not in {theirs:?}");
            }
        }
        for (way, theirs) in [(0, ("torch", "")), (1, ("wall_torch", "north")), (4, ("wall_torch", "east"))] {
            let state = reg.state(theirs.0, |k| (k == "facing").then_some(theirs.1)).unwrap();
            let pose = pose(Shape::Torch, way).unwrap();
            let (from, to) = pose.pointed();
            let e = Element { from, to, rotation: None, faces: Vec::new() };
            let [a, b] = [from, to].map(|c| placed(&e, pose.turns, c));
            let theirs = bounds(state);
            assert!(
                (0..3).all(|i| (a[i].min(b[i]) - theirs[i]).abs() < 0.01 && (a[i].max(b[i]) - theirs[i + 3]).abs() < 0.01),
                "{way}: {a:?} {b:?} {theirs:?}"
            );
            // It leans away from its wall.
            let stick = &pose.elements()[0];
            let [low, high] = [stick.from[1], stick.to[1]].map(|y| placed(stick, pose.turns, [8.0, y, (stick.from[2] + stick.to[2]) / 2.0]));
            assert!(high[1] > low[1] + 9.0);
            assert_eq!([(high[0] - low[0]).round(), (high[2] - low[2]).round()], [[0.0, 0.0], [0.0, -4.0], [0.0; 2], [0.0; 2], [4.0, 0.0]][way]);
        }
    }

    /// A lever's stick on Bedrock points where the game's does, wherever it is.
    #[test]
    fn a_lever_leans_as_the_games() {
        for s in states(Shape::Lever) {
            let pose = pose(Shape::Lever, s).unwrap();
            let (folder, (x, y)) = java_model(Shape::Lever, s);
            // The game's `lever_on`, which is one that is off, leans by 45 degrees about x, then `blockstates`
            // turn all of it: x first, and what is on top goes to the north with 90 degrees.
            let angle = if folder == "lever/" { 45.0f32 } else { -45.0 };
            let tip = [8.0, 1.0 + 10.0 * angle.to_radians().cos(), 8.0 + 10.0 * angle.to_radians().sin()];
            let tip = (0..y / 90).fold(turned_over(tip, x / 90), |[x, y, z], _| [16.0 - z, y, x]);
            let stick = &pose.elements()[1];
            let ours = placed(stick, pose.turns, [8.0, stick.to[1], (stick.from[2] + stick.to[2]) / 2.0]);
            assert!((0..3).all(|i| (ours[i] - tip[i]).abs() < 0.01), "{s}: {ours:?} {tip:?}");
        }
    }

    #[test]
    fn a_lever_has_an_item_with_a_foot() {
        let one = |v: u8| {
            let mut image = Image::new(16, 16);
            image.rgba.fill(v);
            image.encode_png()
        };
        let made = Image::decode_png(&icon(Shape::Lever, &one(255), &one(200))).unwrap();
        let at = |x: usize, y: usize| made.rgba[(y * 16 + x) * 4];
        assert_eq!((at(7, 3), at(8, 12), at(5, 13), at(10, 15), at(5, 12), at(11, 14), at(7, 2)), (255, 255, 200, 200, 0, 0, 0));
        assert_eq!(icon(Shape::Torch, b"as it is", b""), b"as it is");
    }
}
