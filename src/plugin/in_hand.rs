//! How an item lies in the hand of whoever holds it (`custom-item.in-hand` in the plugin API):
//! larger than the game's own, or with another picture than in a slot.
//!
//! - **Java**: its item definition shows the plain picture in slots, frames and on the ground,
//!   as that of vanilla's spears does, and anywhere else a second model whose `display` holds
//!   it as vanilla's `item/handheld` does, only larger and by another point of it.
//! - **Bedrock**: an attachable on the bone of the right hand, whose geometry is the picture
//!   with its outline drawn out to the thickness of a pixel. From outside it is held as Java
//!   holds it, worked out from the way Java's client gets from the arm to the item
//!   (`ItemInHandLayer`); through the player's own eyes as bedrock-wiki's "High Resolution
//!   Items" has it. (What that page has for outside agrees with Java's, which is how the two
//!   were brought to the same axes.)

use super::content;
use super::{HeldPose, InHand, ItemBehaviour};
use crate::skin::image::Image;
use serde_json::{Value as Json, json};

/// Where the game holds its own tools, along the picture's diagonal.
const GRIP: f32 = 0.2;

/// What is wrong with it, if anything.
pub fn problem(h: &InHand, b: &ItemBehaviour) -> Option<String> {
    if matches!(b, ItemBehaviour::Armour(_) | ItemBehaviour::Shield(_)) {
        return Some("armour and shields cannot say how they lie in a hand".into());
    }
    if !(0.25..=4.0).contains(&h.size) {
        return Some("its size in the hand must be 0.25 to 4".into());
    }
    if !(0.0..=1.0).contains(&h.grip) {
        return Some("where it is held must be 0 to 1".into());
    }
    if !(0.0..=90.0).contains(&h.lean) {
        return Some("how far it leans must be 0 to 90 degrees".into());
    }
    h.texture
        .as_ref()
        .and_then(|png| content::texture_problem("picture in the hand", png))
}

type Mat = [[f32; 3]; 3];

/// Rx Ry Rz, right-handed: Java's `display` rotation (degrees).
fn turn(deg: [f32; 3]) -> Mat {
    let [(sx, cx), (sy, cy), (sz, cz)] = deg.map(|d| d.to_radians().sin_cos());
    let x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    times(times(x, y), z)
}

fn times(a: Mat, b: Mat) -> Mat {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn apply(m: Mat, v: [f32; 3]) -> [f32; 3] {
    m.map(|row| (0..3).map(|k| row[k] * v[k]).sum())
}

fn transposed(m: Mat) -> Mat {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

fn round(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

/// How far along the picture (in sixteenths of a block at its plain size) a grip is from its
/// middle, which it turns round.
fn along(grip: f32) -> [f32; 3] {
    [(grip - 0.5) * 16.0, (grip - 0.5) * 16.0, 0.0]
}

/// How vanilla holds an item: its turn, place and size, from outside and through the player's
/// own eyes, and where along the picture's diagonal.
struct Hold {
    outside: ([f32; 3], [f32; 3], f32),
    own: ([f32; 3], [f32; 3], f32),
    grip: f32,
}

/// `item/handheld`, `item/bow` and `item/crossbow`.
fn hold(pose: Option<HeldPose>) -> Hold {
    let own = |turn| (turn, [1.13, 3.2, 1.13], 0.68);
    match pose {
        Some(HeldPose::Bow) => Hold {
            outside: ([-80.0, 260.0, -40.0], [-1.0, -2.0, 2.5], 0.9),
            own: own([0.0, -90.0, 25.0]),
            grip: 0.5,
        },
        Some(HeldPose::Crossbow) => Hold {
            outside: ([-90.0, 0.0, -60.0], [2.0, 0.1, -3.0], 0.9),
            own: own([-90.0, 0.0, -55.0]),
            grip: 0.5,
        },
        _ => Hold {
            outside: ([0.0, -90.0, 55.0], [0.0, 4.0, 0.5], 0.85),
            own: own([0.0, -90.0, 25.0]),
            grip: GRIP,
        },
    }
}

/// Its size through the holder's own eyes: large, but not so that it hides what they look at.
fn own_size(h: &InHand) -> f32 {
    h.size.powf(0.6)
}

/// The turn of a picture that leans forward from there.
fn leant(m: Mat, h: &InHand) -> Mat {
    times(m, turn([0.0, 0.0, h.lean]))
}

/// Where a picture goes that is held at `h` in place of what is held as vanilla has it.
fn moved(m: Mat, at: [f32; 3], scale: f32, was: f32, h: &InHand, size: f32) -> [f32; 3] {
    let old = apply(m, along(was).map(|v| v * scale));
    let new = apply(leant(m, h), along(h.grip).map(|v| v * scale * size));
    std::array::from_fn(|i| at[i] + old[i] - new[i])
}

/// The `display` of the model in the hand.
pub fn java_display(h: &InHand, pose: Option<HeldPose>) -> Json {
    let hold = hold(pose);
    // (The left hand's is the right one's in a mirror: the client turns the sign of x, and of
    // y's and z's turn.)
    let place = |(deg, at, scale): ([f32; 3], [f32; 3], f32), size: f32, left: bool| {
        let at = moved(turn(deg), at, scale, hold.grip, h, size).map(|v| round(v.clamp(-80.0, 80.0)));
        let deg = [deg[0], deg[1], round(deg[2] + h.lean)];
        let deg = if left {
            [deg[0], -deg[1], -deg[2]]
        } else {
            deg
        };
        let wide = round((scale * size).min(4.0));
        // Not as thick as it is long, as vanilla's spears are.
        let thick = round(scale * size.sqrt());
        json!({ "rotation": deg, "translation": at, "scale": [wide, wide, thick] })
    };
    json!({
        "thirdperson_righthand": place(hold.outside, h.size, false),
        "thirdperson_lefthand": place(hold.outside, h.size, true),
        "firstperson_righthand": place(hold.own, own_size(h), false),
        "firstperson_lefthand": place(hold.own, own_size(h), true),
    })
}

/// The item definition: `flat` in slots, frames and on the ground, `held` in a hand.
pub fn java_item(flat: Json, held: Json) -> Json {
    json!({
        "type": "minecraft:select",
        "property": "minecraft:display_context",
        "cases": [{ "when": ["gui", "ground", "fixed", "on_shelf"], "model": flat }],
        "fallback": held,
    })
}

/// Where the hand's bone turns (from it to the item as `ItemInHandLayer` goes there), in the
/// geometry's own frame.
const HAND: [f32; 3] = [0.0, -3.0, -3.0];
/// The picture's axes (right, up, towards who sees it) in the geometry, whose frame here is
/// right-handed: z turned round.
const PICTURE: Mat = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];

/// A turn as Bedrock's files write it: Rz(-z) Ry(-y) Rx(x) in a right-handed frame.
fn bedrock_degrees(m: Mat) -> [f32; 3] {
    let y = (-m[2][0]).clamp(-1.0, 1.0).asin();
    let (x, z) = if y.cos() > 1e-4 {
        (m[2][1].atan2(m[2][2]), m[1][0].atan2(m[0][0]))
    } else {
        ((-m[1][2]).atan2(m[1][1]), 0.0)
    };
    [
        round(x.to_degrees()),
        round(-y.to_degrees()),
        round(-z.to_degrees()),
    ]
}

fn bedrock_turn(deg: [f32; 3]) -> Mat {
    let [x, y, z] = deg;
    times(
        times(turn([0.0, 0.0, -z]), turn([0.0, -y, 0.0])),
        turn([x, 0.0, 0.0]),
    )
}

/// The files of Bedrock's pack for an item: `name` is its name there, `picture` the path of
/// what is drawn in the hand.
pub fn bedrock_files(
    id: &str,
    name: &str,
    h: &InHand,
    picture: &str,
    png: &[u8],
    files: &mut Vec<(String, Vec<u8>)>,
) {
    let Ok(image) = Image::decode_png(png) else {
        return;
    };
    let mut push = |path: String, v: Json| files.push((path, v.to_string().into_bytes()));
    push(
        format!("models/entity/{name}.geo.json"),
        geometry(name, &image),
    );
    // From outside: Java's way there, in the geometry's frame.
    let hold = hold(None);
    let (deg, at, scale) = hold.outside;
    let way: Mat = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];
    let there = times(way, turn(deg));
    let at = moved(there, apply(way, at), scale, hold.grip, h, h.size);
    let outside = (
        bedrock_degrees(times(leant(there, h), transposed(PICTURE))),
        [HAND[0] + at[0], HAND[1] + at[1], HAND[2] - at[2]],
        scale,
    );
    let own = times(bedrock_turn([45.0, -15.0, 30.0]), PICTURE);
    let at = moved(
        own,
        [-6.0, 0.0, 1.0],
        1.7,
        hold.grip,
        h,
        own_size(h),
    );
    let own_turn = bedrock_degrees(times(leant(own, h), transposed(PICTURE)));
    let own = (own_turn, [at[0], at[1], -at[2]], 1.7);
    let pose = |(deg, at, scale): ([f32; 3], [f32; 3], f32), size: f32| {
        let long = round(scale * size);
        json!({ "loop": true, "bones": { "rightitem": { "rotation": deg, "position": at.map(round), "scale": [round(scale * size.sqrt()), long, long] } } })
    };
    push(
        format!("animations/{name}.json"),
        json!({ "format_version": "1.10.0", "animations": { format!("animation.{name}.outside"): pose(outside, h.size), format!("animation.{name}.own"): pose(own, own_size(h)) } }),
    );
    push(
        format!("attachables/{name}.json"),
        json!({
            "format_version": "1.10.0",
            "minecraft:attachable": { "description": {
                "identifier": id,
                "materials": { "default": "entity_alphatest", "enchanted": "entity_alphatest_glint" },
                "textures": { "default": picture, "enchanted": "textures/misc/enchanted_item_glint" },
                "geometry": { "default": format!("geometry.{name}") },
                "animations": { "outside": format!("animation.{name}.outside"), "own": format!("animation.{name}.own") },
                "scripts": { "animate": [{ "own": "c.is_first_person" }, { "outside": "!c.is_first_person" }] },
                "render_controllers": ["controller.render.item_default"],
            } },
        }),
    );
}

/// The picture with a rim round what is drawn, one sixteenth of a block thick: it stands
/// across the hand, its right to the front.
fn geometry(name: &str, image: &Image) -> Json {
    let side = image.w.min(image.h) as i32;
    let px = 16.0 / side as f32;
    let at = |x: i32, y: i32| {
        let inside = (0..side).contains(&x) && (0..side).contains(&y);
        inside
            .then(|| image.get(x as u32, y as u32))
            .filter(|c| c[3] >= 128)
    };
    let cube = |x: i32, y: i32, w: i32, h: i32, face: &str| {
        let (z, top) = (8.0 - (x + w) as f32 * px, 8.0 - y as f32 * px);
        // (The rim shows the pixel it goes round, and up and down faces only one of them.)
        let uv = json!({ "uv": [x, y], "uv_size": [1, if matches!(face, "up" | "down") { 1 } else { h }] });
        json!({ "origin": [-0.5, round(top - h as f32 * px), round(z)], "size": [1, round(h as f32 * px), round(w as f32 * px)], "uv": { face: uv } })
    };
    let mut cubes = vec![json!({
        "origin": [-0.5, -8, -8],
        "size": [1, 16, 16],
        "uv": { "east": { "uv": [0, 0], "uv_size": [side, side] }, "west": { "uv": [side, 0], "uv_size": [-side, side] } },
    })];
    for a in 0..side {
        for (step, face) in [(-1, "up"), (1, "down")] {
            let rim = |x: i32| at(x, a).filter(|_| at(x, a + step).is_none());
            let mut x = 0;
            while x < side {
                let Some(c) = rim(x) else {
                    x += 1;
                    continue;
                };
                let w = (x..side).take_while(|&i| rim(i) == Some(c)).count() as i32;
                cubes.push(cube(x, a, w, 1, face));
                x += w;
            }
        }
        for (step, face) in [(-1, "south"), (1, "north")] {
            let rim = |y: i32| at(a, y).is_some() && at(a + step, y).is_none();
            let mut y = 0;
            while y < side {
                if !rim(y) {
                    y += 1;
                    continue;
                }
                let h = (y..side).take_while(|&i| rim(i)).count() as i32;
                cubes.push(cube(a, y, 1, h, face));
                y += h;
            }
        }
    }
    json!({
        "format_version": "1.12.0",
        "minecraft:geometry": [{
            "description": {
                "identifier": format!("geometry.{name}"),
                "texture_width": side,
                "texture_height": side,
                "visible_bounds_width": 8,
                "visible_bounds_height": 8,
                "visible_bounds_offset": [0, 1, 0],
            },
            "bones": [{ "name": "rightitem", "pivot": [0, 0, 0], "cubes": cubes }],
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_size(size: f32, grip: f32) -> InHand {
        InHand {
            texture: None,
            size,
            grip,
            lean: 0.0,
        }
    }

    #[test]
    fn the_plain_size_is_held_as_vanilla_holds_it() {
        let d = java_display(&at_size(1.0, GRIP), None);
        assert_eq!(
            d["thirdperson_righthand"],
            json!({ "rotation": [0.0, -90.0, 55.0], "translation": [0.0f32, 4.0, 0.5], "scale": [0.85f32, 0.85f32, 0.85f32] })
        );
        assert_eq!(
            d["firstperson_lefthand"]["rotation"],
            json!([0.0, 90.0, -25.0])
        );
        let bow = java_display(&at_size(1.0, 0.5), Some(HeldPose::Bow));
        assert_eq!(
            bow["thirdperson_righthand"]["translation"],
            json!([-1.0f32, -2.0, 2.5])
        );
    }

    #[test]
    fn a_larger_one_is_held_by_the_same_point() {
        for (size, grip) in [(2.0, GRIP), (1.5, 0.4)] {
            let d = java_display(&at_size(size, grip), None);
            let d = &d["thirdperson_righthand"];
            let at: Vec<f32> = d["translation"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap() as f32)
                .collect();
            let m = turn([0.0, -90.0, 55.0]);
            let held = apply(m, along(grip).map(|v| v * 0.85 * size));
            let vanilla = apply(m, along(GRIP).map(|v| v * 0.85));
            let was = [0.0, 4.0, 0.5];
            for i in 0..3 {
                assert!(
                    (at[i] + held[i] - was[i] - vanilla[i]).abs() < 0.01,
                    "{at:?}"
                );
            }
        }
    }

    #[test]
    fn a_lance_goes_on_where_the_arm_ends() {
        let mut h = at_size(2.0, 0.3);
        h.lean = 80.0;
        let d = java_display(&h, None);
        let r = &d["thirdperson_righthand"]["rotation"];
        assert_eq!(r, &json!([0.0f32, -90.0, 135.0]));
        assert_eq!(d["thirdperson_lefthand"]["rotation"], json!([0.0f32, 90.0, -135.0]));
        // Straight to the picture's bottom, which is where the arm points.
        let tip = apply(turn([0.0, -90.0, 135.0]), [1.0, 1.0, 0.0]);
        assert!(tip[1].abs() < 0.01 && tip[2] < -1.4, "{tip:?}");
        h.lean = 91.0;
        assert!(problem(&h, &ItemBehaviour::Plain).is_some());
    }

    #[test]
    fn bedrock_turns_go_there_and_back() {
        for deg in [
            [15.0, 0.0, -165.0],
            [45.0, -15.0, 30.0],
            [-100.0, 40.0, 5.0],
        ] {
            let (m, back) = (
                bedrock_turn(deg),
                bedrock_turn(bedrock_degrees(bedrock_turn(deg))),
            );
            for i in 0..9 {
                assert!(
                    (m[i / 3][i % 3] - back[i / 3][i % 3]).abs() < 1e-3,
                    "{deg:?}"
                );
            }
        }
    }

    #[test]
    fn bedrock_draws_the_picture_with_a_rim() {
        let mut image = Image::new(16, 16);
        for i in 2..14 {
            image.set(i, 15 - i, [200, 200, 200, 255]);
        }
        let mut files = Vec::new();
        bedrock_files(
            "gems:claymore",
            "flint_gems_claymore",
            &at_size(1.5, 0.15),
            "textures/x",
            &image.encode_png(),
            &mut files,
        );
        assert_eq!(
            files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
            [
                "models/entity/flint_gems_claymore.geo.json",
                "animations/flint_gems_claymore.json",
                "attachables/flint_gems_claymore.json"
            ]
        );
        let geo: Json = serde_json::from_slice(&files[0].1).unwrap();
        let cubes = geo["minecraft:geometry"][0]["bones"][0]["cubes"]
            .as_array()
            .unwrap();
        assert_eq!(cubes.len(), 1 + 12 * 4, "every pixel stands alone");
        let moves: Json = serde_json::from_slice(&files[1].1).unwrap();
        let hold =
            &moves["animations"]["animation.flint_gems_claymore.outside"]["bones"]["rightitem"];
        // The blade points to the front and the picture stands upright across the hand.
        let deg: Vec<f32> = hold["rotation"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() as f32)
            .collect();
        let blade = apply(
            times(bedrock_turn([deg[0], deg[1], deg[2]]), PICTURE),
            [1.0, 1.0, 0.0],
        );
        assert!(blade[2] > 1.3 && blade[0].abs() < 0.01, "{blade:?}");
        // (Out of the way of the ground: it goes ahead as far as it is long.)
        assert!(hold["position"][2].as_f64().unwrap() < -9.0, "{hold}");
    }
}
