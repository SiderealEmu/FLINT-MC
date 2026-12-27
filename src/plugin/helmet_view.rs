//! What players see round them through a helmet of a plugin's own (`armour-spec.view` in the plugin
//! API): a picture over the whole screen with a hole to look through, as with vanilla's carved
//! pumpkin. Only who wears it sees it, and only through their own eyes.
//!
//! - **Java**: the game does this for any item that says so (`equippable`, its `camera_overlay`);
//!   the picture is in the pack.
//! - **Bedrock**: the game does it for the carved pumpkin alone. The model it draws a player's own
//!   hand with hangs on the camera (`plugin::own_body`), so the pack adds a plate to that, close
//!   before the eyes, with the picture on it. The server tells each client which picture that is,
//!   because a pack cannot ask what is worn: by a number of the player (`NUMBER`), and by a
//!   variable for a client that keeps no such number.
//!
//! The plate is as big as the screen is at an ordinary field of view. Beyond it the picture's edges
//! go on, for wider screens and views.
//!
//! Things of data packs may have such a picture too, wherever they are worn or held: packs for Java have it, and
//! `of_packs` makes those for Bedrock's players of them.

use super::content::Item;
use super::item_looks::given;
use super::own_body::{EYES, latest};
use crate::game::{ItemStack, inventory};
use crate::skin::image::Image;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SETTER: &str = "animation.flint.helmet_view.set";
/// What a client plays to be told of its player's helmet (the animation, and a controller).
pub const TELL: (&str, &str) = (SETTER, "flint.helmet_view");

/// The number of the player that says it too: its key among an actor's numbers (the mark variant,
/// which no player has), and how the pack reads it. One more than the variable; 0 is no word of it.
pub const NUMBER: u32 = 43;
const NUMBER_READ: &str = "q.mark_variant";

/// What the picture is made of with Vibrant Visuals, which takes no notice of `ignore_lighting`:
/// metal (so that light is not spread by it), rough, and shining by itself by half. Without it the
/// sun, shadows and the patterns of light under water run over the picture. (All of its own light
/// would outshine the view in dark water.)
const MADE_OF: [u8; 4] = [255, 128, 255, 0];

/// How far before the eyes the plate is, in the model's pixels: nearer than hands and what they
/// hold, which are seen through the hole.
const AHEAD: f64 = 3.0;
/// Half the plate's height: what a view of 65 degrees sees at that distance. (The game's is 60
/// until a player changes it.)
const HALF_HIGH: f64 = 1.91;
const HALF_WIDE: f64 = HALF_HIGH * 16.0 / 9.0;
/// How far the edges go on to each side: enough for 110 degrees on the widest screens.
const BEYOND: f64 = 10.0;
/// The pictures of packs are made this large if they are half seen through somewhere, and no more than so many are taken.
const PATTERN: [u32; 2] = [640, 360];
const MOST: usize = 64;
/// The size the plate's model takes the picture to have. (Whatever it has is stretched to that.)
const PICTURE: [f64; 2] = [320.0, 180.0];

/// What `camera_overlay` calls the picture of a helmet.
pub fn java_name(id: &str) -> String {
    let (ns, name) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("{ns}:misc/view/{name}")
}

/// Where the game looks for that picture in Java's pack.
pub fn java_path(id: &str) -> String {
    let (ns, name) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{ns}/textures/misc/view/{name}.png")
}

/// Where a helmet's picture is in the Bedrock pack, without its ending.
pub fn bedrock_path(it: &Item) -> String {
    format!("textures/flint/view/{}", it.icon)
}

/// The helmets there are pictures for, in their order.
fn helmets(items: &[Item]) -> impl Iterator<Item = &Item> {
    items.iter().filter(|it| it.uses.as_ref().is_some_and(|u| u.view.is_some()))
}

/// Whether any of them has one.
pub fn any(items: &[Item]) -> bool {
    helmets(items).next().is_some()
}

/// A picture that a pack for Java's game lays over the screen of who wears or holds a thing.
pub struct OfPack {
    /// What `camera_overlay` calls it.
    pub name: String,
    /// As Bedrock's game can draw it.
    png: Vec<u8>,
}

/// Those that data packs name (`equippable`, its `camera_overlay`), out of the packs' files for Java's game or that game itself.
pub fn of_packs(java: &BTreeMap<String, Vec<u8>>) -> Vec<OfPack> {
    let named = given::overlays();
    if named.is_empty() {
        return Vec::new();
    }
    let games = super::item_looks::games();
    let of = |name: String| {
        let (ns, path) = name.split_once(':')?;
        let own = java.get(&format!("assets/{ns}/textures/{path}.png")).cloned();
        let png = for_bedrock(&own.or_else(|| (ns == "minecraft").then(|| games(path)).flatten())?)?;
        Some(OfPack { name, png })
    };
    named.into_iter().filter_map(of).take(MOST).collect()
}

/// A picture without anything in it that is half seen through, which Bedrock's game does not draw: there it is a pattern of dots.
fn for_bedrock(png: &[u8]) -> Option<Vec<u8>> {
    /// From which share of 16 on a dot is there, by its place among four by four.
    const FROM: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    let from = Image::decode_png_within(png, 4096).ok()?;
    let half = |p: [u8; 4]| (8..=247).contains(&p[3]);
    let [w, h] = if from.w > PATTERN[0] || from.h > PATTERN[1] || (0..from.w * from.h).any(|i| half(from.get(i % from.w, i / from.w))) {
        PATTERN
    } else {
        [from.w, from.h]
    };
    let mut out = Image::new(w, h);
    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
        let [r, g, b, a] = from.get(x * from.w / w, y * from.h / h);
        if (a as u32 * 16 + 127) / 255 > FROM[(y % 4) as usize][(x % 4) as usize] {
            out.set(x, y, [r, g, b, 255]);
        }
    }
    Some(out.encode_png())
}

fn path_of_pack(n: usize) -> String {
    format!("textures/flint/view/of_a_pack_{n}")
}

/// Where a thing may be worn or held, with what `equippable` calls it.
const PLACES: [(&str, usize); 5] =
    [("head", inventory::HEAD), ("chest", inventory::CHEST), ("legs", inventory::LEGS), ("feet", inventory::FEET), ("offhand", inventory::OFFHAND)];

/// What a player looks through who has this in these slots, and this one in the hand: 0 for nothing, else the picture's place
/// from 1 on. (Java's game would lay several over one another.)
pub fn seen_through<'a>(slot: impl Fn(usize) -> &'a ItemStack, selected: usize) -> usize {
    let Some(c) = super::content::get() else { return 0 };
    let worn = c.of(slot(inventory::HEAD));
    if let Some(at) = worn.and_then(|worn| helmets(&c.items).position(|it| it.id == worn.id)) {
        return at + 1;
    }
    let of_pack = |(place, i): (&str, usize)| {
        let is = slot(i).own_equippable().ok()?;
        let name = is.str("camera_overlay").filter(|_| is.str("slot") == Some(place))?;
        c.views_of_packs.iter().position(|v| v.strip_prefix("minecraft:").unwrap_or(v) == name.strip_prefix("minecraft:").unwrap_or(name))
    };
    let places = PLACES.into_iter().chain([("mainhand", selected)]);
    if c.views_of_packs.is_empty() { None } else { places.into_iter().find_map(of_pack) }.map_or(0, |at| helmets(&c.items).count() + at + 1)
}

/// The expression that tells a client of it, the `nth` one it gets.
pub fn expression(view: usize, nth: u32) -> String {
    latest("v.flint_view_nth", nth, &[("v.flint_view".into(), view.to_string())])
}

/// The plate: the picture, and its edges on all sides.
fn plate() -> Vec<Value> {
    let [w, h] = PICTURE;
    // From, how long, and where in the picture that is: the edge before, the picture, the edge after.
    let across = |half: f64, all: f64| [(-half - BEYOND, BEYOND, 0.0, 1.0), (-half, half * 2.0, 0.0, all), (half, BEYOND, all - 1.0, 1.0)];
    let mut out = Vec::new();
    for (x, wide, u, du) in across(HALF_WIDE, w) {
        // (Upwards, while the picture goes down.)
        for (y, high, v, dv) in across(HALF_HIGH, h) {
            // The face towards the eyes, which look along +z with +x to their right.
            out.push(json!({
                "origin": [x, EYES + y, AHEAD], "size": [wide, high, 0],
                "uv": { "north": { "uv": [u, h - v - dv], "uv_size": [du, dv] } }
            }));
        }
    }
    out
}

/// What Bedrock's pack needs for it besides the pictures of plugins' helmets. `looks` is `own_body::looks_of_players`.
pub fn bedrock_files(looks: &mut Value, items: &[Item], of_packs: &[OfPack], files: &mut Vec<(String, Vec<u8>)>) {
    let file = |v: Value| v.to_string().into_bytes();
    files.push((
        "models/entity/flint_helmet_view.geo.json".into(),
        file(json!({
            "format_version": "1.12.0",
            "minecraft:geometry": [{
                "description": {
                    "identifier": "geometry.flint.helmet_view", "texture_width": PICTURE[0], "texture_height": PICTURE[1],
                    "visible_bounds_width": 6, "visible_bounds_height": 6, "visible_bounds_offset": [0, 1, 0]
                },
                "bones": [{ "name": "flint_helmet_view", "pivot": [0, EYES, 0], "cubes": plate() }]
            }]
        })),
    ));
    files.push((
        "animations/flint_helmet_view.animation.json".into(),
        file(json!({ "format_version": "1.8.0", "animations": { SETTER: { "loop": false, "animation_length": 0.05 } } })),
    ));
    let view = format!("({NUMBER_READ} > 0 ? {NUMBER_READ} - 1 : (v.flint_view ?? 0))");
    files.extend(of_packs.iter().enumerate().map(|(n, view)| (format!("{}.png", path_of_pack(n)), view.png.clone())));
    let paths: Vec<String> = helmets(items).map(bedrock_path).chain((0..of_packs.len()).map(path_of_pack)).collect();
    for path in &paths {
        let picture = path.rsplit('/').next().unwrap_or(path);
        let made = json!({ "format_version": "1.21.30", "minecraft:texture_set": { "color": picture, "metalness_emissive_roughness_subsurface": MADE_OF } });
        files.push((format!("{path}.texture_set.json"), file(made)));
    }
    let names: Vec<String> = (0..paths.len()).map(|i| format!("Texture.flint_view_{i}")).collect();
    files.push((
        "render_controllers/flint_helmet_view.render_controllers.json".into(),
        file(json!({ "format_version": "1.8.0", "render_controllers": { "controller.render.flint_helmet_view": {
            "arrays": { "textures": { "Array.flint_view": names } },
            "geometry": "Geometry.flint_helmet_view",
            "materials": [{ "*": "Material.flint_helmet_view" }],
            "textures": [format!("Array.flint_view[{view} - 1]")],
            // (As bright at night as by day, like Java's.)
            "ignore_lighting": true
        } } })),
    ));

    let d = &mut looks["minecraft:client_entity"]["description"];
    d["materials"]["flint_helmet_view"] = json!("entity_alphatest");
    d["geometry"]["flint_helmet_view"] = json!("geometry.flint.helmet_view");
    for (i, path) in paths.iter().enumerate() {
        d["textures"][format!("flint_view_{i}")] = json!(path);
    }
    let seen = format!("{view} > 0 && (v.is_first_person ?? 0) && q.is_alive && !q.is_spectator && !q.is_sleeping && !(v.is_paperdoll ?? 0)");
    if let Some(list) = d["render_controllers"].as_array_mut() {
        list.push(json!({ "controller.render.flint_helmet_view": seen }));
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::{Declared, Registry, check, get, tests::with_content};
    use super::*;
    use crate::game::sim::commands::start_packs::own_process;

    /// The place in the picture (0 to 1, from its left and top) seen at a place on the screen
    /// (-1 to 1 from its middle, to the right and up), at a field of view and a screen's shape.
    fn seen_at(x: f64, y: f64, view: f64, shape: f64) -> (f64, f64) {
        let half = AHEAD * (view / 2.0).to_radians().tan();
        let (x, y) = (x * half * shape, EYES + y * half);
        let at = |v: &Value| [0, 1].map(|i| v[i].as_f64().unwrap());
        let c = plate().into_iter().find(|c| {
            let (from, size) = (at(&c["origin"]), at(&c["size"]));
            (from[0]..=from[0] + size[0]).contains(&x) && (from[1]..=from[1] + size[1]).contains(&y)
        });
        let c = c.expect("the plate covers the screen");
        let (from, size, uv, part) = (at(&c["origin"]), at(&c["size"]), at(&c["uv"]["north"]["uv"]), at(&c["uv"]["north"]["uv_size"]));
        ((uv[0] + (x - from[0]) / size[0] * part[0]) / PICTURE[0], (uv[1] + (1.0 - (y - from[1]) / size[1]) * part[1]) / PICTURE[1])
    }

    #[test]
    fn what_is_half_seen_through_is_a_pattern() {
        // A frame, glass in it that is seen through by three quarters, and a hole.
        let mut img = Image::new(16, 16);
        for (x, y) in (0..16).flat_map(|y| (0..16).map(move |x| (x, y))) {
            let edge = x.min(y).min(15 - x).min(15 - y);
            img.set(x, y, [10, 20, 30, [255, 64, 64, 0, 0, 0, 0, 0][edge as usize]]);
        }
        let made = Image::decode_png(&for_bedrock(&img.encode_png()).unwrap()).unwrap();
        assert_eq!([made.w, made.h], PATTERN);
        let share = |x: u32, y: u32| (0..256).filter(|i| made.get(x + i % 16, y + i / 16)[3] == 255).count();
        assert_eq!([share(0, 0), share(48, 48), share(320, 180)], [256, 64, 0]);
        // One that knows only full and nothing stays as it is.
        img.rgba.chunks_mut(4).for_each(|p| p[3] = if p[3] == 255 { 255 } else { 0 });
        let made = Image::decode_png(&for_bedrock(&img.encode_png()).unwrap()).unwrap();
        assert!((made.w, made.h) == (16, 16) && made.rgba.iter().skip(3).step_by(4).eq(img.rgba.iter().skip(3).step_by(4)));
        assert!(for_bedrock(b"no picture").is_none());
    }

    #[test]
    fn a_scope_and_a_diving_helmet_of_packs() {
        // (What was seen of the packs counts for the whole process.)
        let Some(_) = own_process(module_path!(), "a_scope_and_a_diving_helmet_of_packs") else { return };
        given::want();
        given::seen(
            "function/scope.mcfunction",
            br#"item modify entity @s weapon.mainhand {components:{"minecraft:equippable":{"camera_overlay":"cool:misc/scope","slot":"mainhand"}}}"#,
        );
        given::seen("recipe/helmet.json", br#"{"result":{"id":"stone","components":{"equippable":{"slot":"head","camera_overlay" : "cool:misc/diving"}}}}"#);
        given::seen("recipe/other.json", br#"{"result":{"id":"stone","components":{"equippable":{"slot":"head","camera_overlay":"cool:misc/nowhere"}}}}"#);
        let png = Image::new(16, 9).encode_png();
        let java = ["scope", "diving"].map(|n| (format!("assets/cool/textures/misc/{n}.png"), png.clone())).into_iter().collect();
        let mut checked = check(Declared::default());
        checked.sees_through(of_packs(&java), json!({ "minecraft:client_entity": { "description": { "textures": {}, "render_controllers": [] } } }));
        let _content = with_content(Registry::build(checked, 900).expect("views"));
        let c = get().unwrap();
        assert_eq!(c.views_of_packs, ["cool:misc/diving", "cool:misc/scope"]);
        let pack = super::super::zip::read(&c.bedrock_pack().expect("a pack for them alone").zip);
        let text = |path: &str| String::from_utf8(pack.iter().find(|(n, _)| n == path).unwrap().1.clone()).unwrap();
        assert!(text("entity/player.entity.json").contains(r#""flint_view_1":"textures/flint/view/of_a_pack_1""#));
        assert!(pack.iter().any(|(n, _)| n == "textures/flint/view/of_a_pack_1.png") && c.java_pack().is_none());
        // It is seen where the thing says that it is worn, and nowhere else.
        let none = ItemStack::EMPTY;
        let stack = |s: &str| crate::command::args::item_stack(s).unwrap();
        let (helmet, scope) = (
            stack(r#"stone[equippable={slot:"head",camera_overlay:"cool:misc/diving"}]"#),
            stack(r#"stick[equippable={slot:"mainhand",camera_overlay:"cool:misc/scope"}]"#),
        );
        let has = |at: usize, s: &ItemStack, selected| seen_through(|i| if i == at { s } else { &none }, selected);
        assert_eq!(
            [has(inventory::HEAD, &helmet, 0), has(inventory::CHEST, &helmet, 0), has(3, &scope, 3), has(3, &scope, 4), has(3, &helmet, 3)],
            [1, 0, 2, 0, 0]
        );
    }

    #[test]
    fn the_picture_covers_every_screen() {
        let near = |a: (f64, f64), b: (f64, f64)| assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01, "{a:?} is not {b:?}");
        near(seen_at(0.0, 0.0, 65.0, 16.0 / 9.0), (0.5, 0.5));
        near(seen_at(-1.0, 1.0, 65.0, 16.0 / 9.0), (0.0, 0.0));
        near(seen_at(1.0, -1.0, 65.0, 16.0 / 9.0), (1.0, 1.0));
        near(seen_at(0.5, 0.5, 65.0, 16.0 / 9.0), (0.75, 0.25));
        // A phone sees more to the sides: the edge goes on. So it does with the widest view.
        near(seen_at(1.0, 0.0, 65.0, 2.2), (1.0, 0.5));
        near(seen_at(-1.0, -1.0, 110.0, 2.2), (0.0, 1.0));
        // A tablet less.
        near(seen_at(1.0, 0.0, 65.0, 4.0 / 3.0), (0.875, 0.5));
    }
}
