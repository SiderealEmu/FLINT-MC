//! Beds of plugins' own (`Shape::Bed`, plugin API 0.133).
//!
//! To the game they are vanilla's, state by state (`data::blocks`), so people and villagers sleep in
//! them, nights are skipped, and they are where one comes back to.
//!
//! Each is drawn with a model over both of its halves: the plugin's own, or one with the form of
//! vanilla's that Flint makes of two pictures (`made_of`). `halves` cuts it where the halves meet, and
//! each half is drawn with its part of it.
//!
//! A Java client is shown real beds that somebody is in, which look like empty ones
//! (`data::java_blocks`): it lays a sleeper down along such a block and bounces off it by itself. A
//! Bedrock client does that with the game's own beds alone, so it sees one of those for as long as
//! somebody is in the bed, of the colour that is nearest (`color`).

use super::models::{Element, Face, FaceTex, Model};
use super::whole;
use crate::data::blocks::Shape;
use crate::data::java_blocks::way_turned;
use crate::skin::image::Image;

/// Where the head half of a bed is that faces north, from its foot half.
pub const HEAD: [[i8; 3]; 1] = [[0, 0, -1]];

/// The box one lies on, points at and walks against, in each half.
pub const BOX: ([f32; 3], [f32; 3]) = ([0.0; 3], [16.0, 9.0, 16.0]);

/// The folders of the Java models of foot halves and of head halves.
pub const FOLDERS: [&str; 2] = ["bed/", "bed_head/"];

/// The boxes of a bed's model in its foot half and in its head half, each told from that half's own
/// corner.
pub fn halves(elements: &[Element]) -> [Vec<Element>; 2] {
    let mut parts = whole::split(elements, &HEAD).into_iter();
    [parts.next().unwrap_or_default(), parts.next().unwrap_or_default()]
}

/// Why a bed cannot be drawn with these boxes, if it cannot.
pub fn problem(elements: &[Element]) -> Option<String> {
    let [foot, head] = halves(elements);
    let not = |half: &str, at: &str| Some(format!("nothing of it is in the {half} half ({at})"));
    if foot.is_empty() {
        return not("foot", "0 to 16 from the north to the south");
    }
    if head.is_empty() {
        return not("head", "-16 to 0 from the north to the south");
    }
    whole::problem(elements, &HEAD)
}

/// How Java draws one of its states: the folder of the model, and how far that is turned about x and
/// y.
pub fn java_model(state: usize) -> (&'static str, (u32, u32)) {
    let bed = Shape::Bed(0);
    (FOLDERS[(bed.says(state, "part") == "head") as usize], (0, way_turned(bed.says(state, "facing"))))
}

/// The colours of the game's beds, by their numbers: about what its wool looks like.
const COLORS: [[u8; 3]; 16] = [
    [234, 236, 237],
    [241, 118, 20],
    [189, 69, 180],
    [58, 175, 217],
    [249, 198, 40],
    [112, 185, 26],
    [238, 141, 172],
    [63, 68, 72],
    [142, 142, 135],
    [21, 138, 145],
    [122, 42, 173],
    [53, 57, 157],
    [114, 72, 41],
    [85, 110, 28],
    [161, 39, 35],
    [21, 21, 26],
];

/// Which colour of the game's beds a picture looks most like: the one that most of its pixels are
/// nearest to (red for one that cannot be read).
pub fn color(png: &[u8]) -> u8 {
    let Ok(picture) = Image::decode_png(png) else { return RED };
    let mut votes = [0u32; 16];
    for p in picture.rgba.chunks_exact(4).filter(|p| p[3] > 127) {
        votes[nearest([p[0], p[1], p[2]]) as usize] += 1;
    }
    (0..16).filter(|&i| votes[i as usize] > 0).max_by_key(|&i| (votes[i as usize], 16 - i)).unwrap_or(RED)
}

const RED: u8 = 14;
/// White, light gray, gray and black, each with how bright the darkest is that looks like it.
const GRAYS: [(u8, u8); 4] = [(0, 175), (8, 105), (7, 45), (15, 0)];

/// The colour of the game's that is nearest to one. What is hardly coloured goes by how bright it is,
/// all else by its hue before anything else, as people name colours.
fn nearest(color: [u8; 3]) -> u8 {
    let (hue, strong, bright) = hue(color);
    if strong < 0.35 || bright < 32.0 {
        return GRAYS.iter().find(|(_, from)| bright >= *from as f32).map_or(15, |(gray, _)| *gray);
    }
    let away = |i: &u8| {
        let (h, s, b) = self::hue(COLORS[*i as usize]);
        let turn = (h - hue).abs();
        turn.min(360.0 - turn) * 2.0 + (b - bright).abs() * 0.5 + (s - strong).abs() * 75.0
    };
    (0..16).filter(|i| GRAYS.iter().all(|(gray, _)| gray != i)).min_by(|a, b| away(a).total_cmp(&away(b))).unwrap_or(RED)
}

/// A colour's hue in degrees, how strong it is (0 to 1), and how bright (0 to 255).
fn hue(color: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = color.map(f32::from);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    if range == 0.0 {
        return (0.0, 0.0, most);
    }
    let sixth = match most {
        _ if most == r => (g - b) / range,
        _ if most == g => (b - r) / range + 2.0,
        _ => (r - g) / range + 4.0,
    };
    ((sixth * 60.0).rem_euclid(360.0), range / most, most)
}

/// The keys of the pictures of a bed that Flint makes: the foot half and the head half from above, and
/// everything else.
const KEYS: [&str; 3] = ["foot", "head", "rest"];

/// How many sixteenths of the sides the cover hangs down, of the six they are high.
const HANGS: u32 = 4;
const SIDE: u32 = 6;

/// The wood of the frame.
const WOOD: [u8; 3] = [122, 92, 56];

/// The model of a bed of the form of vanilla's, with a picture for each half from above, the foot of
/// the bed at the bottom of the foot half's and the pillow at the top of the head half's. The cover
/// hangs down at the sides as it ends there, over a frame of wood. `k` is the model's place among all.
pub fn made_of(id: String, foot: &[u8], head: &[u8], k: usize) -> Model {
    let element = |from: [f32; 3], to: [f32; 3], faces: Vec<(Face, usize, [f32; 4])>| Element {
        from,
        to,
        rotation: None,
        faces: faces.into_iter().map(|(face, key, uv)| (face, FaceTex { key, uv, rotation: 0 })).collect(),
    };
    let (whole, planks) = ([0.0, 0.0, 16.0, 16.0], [8.0, 0.0, 16.0, 8.0]);
    // (The sides are rows of the rest's left half, which is as wide as a block: see `rest`.)
    let side = |row: usize| [0.0, row as f32 * 3.0, 8.0, row as f32 * 3.0 + 3.0];
    let end = [8.0, 0.0, 16.0, 3.0];
    let bed = |z: f32, key: usize, more: (Face, usize, [f32; 4])| {
        let row = key * 2;
        let faces = vec![(Face::Up, key, whole), (Face::Down, 2, planks), (Face::West, 2, side(row)), (Face::East, 2, side(row + 1)), more];
        element([0.0, 3.0, z], [16.0, 9.0, z + 16.0], faces)
    };
    let leg = |x: f32, z: f32| {
        let faces = [Face::Down, Face::North, Face::South, Face::West, Face::East].map(|face| (face, 2, [8.0, 8.0, 9.5, 9.5]));
        element([x, 0.0, z], [x + 3.0, 3.0, z + 3.0], faces.to_vec())
    };
    let elements =
        vec![bed(0.0, 0, (Face::South, 2, side(4))), bed(-16.0, 1, (Face::North, 2, end)), leg(0.0, 13.0), leg(13.0, 13.0), leg(0.0, -16.0), leg(13.0, -16.0)];
    let textures = vec![foot.to_vec(), head.to_vec(), rest(foot, head).encode_png()];
    Model { actor: id.clone(), skin: 0, id, elements, keys: KEYS.map(String::from).to_vec(), textures, rid: super::models::FIRST_RID + k as i32, reach: 2 }
}

/// What a bed that Flint makes has on its sides, twice as wide as the pictures it is made for. On the
/// left, one below the other: the west and the east side of the foot half, those of the head half, and
/// the end at the feet. On the right wood.
fn rest(foot: &[u8], head: &[u8]) -> Image {
    let [foot, head] = [foot, head].map(|png| Image::decode_png(png).unwrap_or_else(|_| Image::new(16, 16)));
    // (How fine it is: pixels to a sixteenth of a block.)
    let fine = (foot.w.max(head.w) / 16).max(1);
    let wide = 16 * fine;
    let mut out = Image::new(wide * 2, wide * 2);
    let shaded = |[r, g, b, a]: [u8; 4], part: f32| [(r as f32 * part) as u8, (g as f32 * part) as u8, (b as f32 * part) as u8, a];
    let wood = |x: u32, y: u32| {
        // Boards with a dark line between them, and a grain.
        let (board, along) = (y / fine, x / fine);
        let part = if board % 4 == 3 { 0.72 } else { 0.94 + ((along * 7 + board * 13) % 5) as f32 * 0.03 };
        shaded([WOOD[0], WOOD[1], WOOD[2], 255], part.min(1.0))
    };
    for y in 0..wide * 2 {
        for x in wide..wide * 2 {
            out.set(x, y, wood(x, y));
        }
    }
    // Where on the picture of its half a side's cover comes from: the outermost line of it.
    type At = fn(u32, u32) -> (u32, u32);
    let sides: [(&Image, At); 5] = [
        (&foot, |along, _| (0, along)),
        (&foot, |along, last| (last, last - along)),
        (&head, |along, _| (0, along)),
        (&head, |along, last| (last, last - along)),
        (&foot, |along, last| (along, last)),
    ];
    for (row, (picture, at)) in sides.into_iter().enumerate() {
        for y in 0..SIDE * fine {
            for x in 0..wide {
                let (px, py) = at(x * picture.w / wide, picture.w - 1);
                let cover = picture.get(px, py);
                let is_cover = y < HANGS * fine && cover[3] > 0;
                let pixel = if is_cover { shaded(cover, 0.98 - 0.06 * (y / fine) as f32) } else { wood(x, y) };
                out.set(x, row as u32 * SIDE * fine + y, pixel);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(side: u32, color: [u8; 4]) -> Vec<u8> {
        let mut image = Image::new(side, side);
        (0..side * side).for_each(|i| image.set(i % side, i / side, color));
        image.encode_png()
    }

    #[test]
    fn a_bed_is_made_of_two_pictures() {
        let (red, white) = (plain(16, [170, 30, 30, 255]), plain(32, [240, 240, 240, 255]));
        let bed = made_of("inn:cot".into(), &red, &white, 3);
        assert_eq!((bed.keys.len(), bed.textures.len(), bed.rid), (3, 3, super::super::models::FIRST_RID + 3));
        assert_eq!(problem(&bed.elements), None);
        // Each half has its mattress and two legs, and none of its boxes reaches past it.
        let halves = halves(&bed.elements);
        for (half, key) in halves.iter().zip([0, 1]) {
            assert_eq!(half.len(), 3);
            assert!(half.iter().all(|e| (0..3).all(|i| e.from[i] >= 0.0 && e.to[i] <= 16.0)), "{half:?}");
            let top = half.iter().flat_map(|e| &e.faces).find(|(face, _)| *face == Face::Up).unwrap();
            assert_eq!((top.1.key, top.1.uv), (key, [0.0, 0.0, 16.0, 16.0]));
        }
        // Nothing is drawn where the halves meet.
        assert!(!halves[0].iter().any(|e| e.from[1] == 3.0 && e.faces.iter().any(|(face, _)| *face == Face::North)));
        // The cover hangs down over the wood, that of the feet at the feet.
        let rest = Image::decode_png(&bed.textures[2]).unwrap();
        assert_eq!((rest.w, rest.h), (64, 64));
        let at = |row: u32, y: u32| rest.get(5, row * 12 + y);
        assert!([0, 1, 4].iter().all(|&row| at(row, 0)[0] > 150 && at(row, 0)[1] < 40), "red at the feet");
        assert!([2, 3].iter().all(|&row| at(row, 0)[1] > 200), "white at the head");
        assert!((0..5).all(|row| at(row, 9)[0] < 130 && at(row, 9)[0] > at(row, 9)[2]), "and wood below");
        // Its item shows all of it.
        let icon = Image::decode_png(&whole::icon(&bed)).unwrap();
        assert!(icon.rgba.chunks_exact(4).filter(|p| p[3] > 200).count() > 900);
    }

    #[test]
    fn a_picture_looks_like_one_of_the_games_colors() {
        assert!((0..16).all(|i| nearest(COLORS[i as usize]) == i), "each is its own");
        // (Red, cyan, white, brown, black, lime, white and pink.)
        for (seen, like) in [
            ([170, 30, 30], 14),
            ([46, 92, 74], 9),
            ([196, 180, 143], 0),
            ([120, 85, 50], 12),
            ([20, 20, 24], 15),
            ([90, 200, 60], 5),
            ([240, 160, 185], 0),
            ([240, 130, 165], 6),
        ] {
            assert_eq!(nearest(seen), like, "{seen:?}");
        }
        // What most of a picture is counts, not what it is on the average.
        let mut quilt = Image::new(16, 16);
        (0..256).for_each(|i| quilt.set(i % 16, i / 16, if i % 3 == 0 { [230, 220, 200, 255] } else { [50, 60, 160, 255] }));
        assert_eq!([color(&quilt.encode_png()), color(&plain(16, [0; 4])), color(&[1, 2])], [11, RED, RED]);
    }

    #[test]
    fn each_half_is_drawn_the_way_the_bed_lies() {
        let bed = Shape::Bed(4);
        let at = |facing: &str, part: &str| java_model(bed.with(bed.with(0, "facing", facing), "part", part));
        assert_eq!(at("north", "foot"), ("bed/", (0, 0)));
        assert_eq!(at("west", "head"), ("bed_head/", (0, 270)));
        assert_eq!(java_model(bed.with(0, "occupied", "true")), java_model(bed.with(0, "occupied", "false")));
        // A model that is in one half alone is no bed.
        let one = super::super::models::box_elements([0.0; 3], [16.0, 5.0, 16.0]);
        assert!(problem(&one).unwrap().contains("head half"));
        let both = super::super::models::box_elements([0.0, 0.0, -16.0], [16.0, 5.0, 16.0]);
        assert_eq!(problem(&both), None);
    }
}
