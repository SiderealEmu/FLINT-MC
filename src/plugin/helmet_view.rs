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

use super::content::Item;
use super::own_body::{EYES, latest};
use crate::game::ItemStack;
use serde_json::{Value, json};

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

/// What a player with this on their head looks through: 0 for nothing, else the picture's place
/// from 1 on.
pub fn seen_through(head: &ItemStack) -> usize {
    let at = super::content::get().and_then(|c| {
        let worn = c.of(head)?;
        helmets(&c.items).position(|it| it.id == worn.id)
    });
    at.map_or(0, |at| at + 1)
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

/// What Bedrock's pack needs for it besides the pictures. `looks` is `own_body::looks_of_players`.
pub fn bedrock_files(looks: &mut Value, items: &[Item], files: &mut Vec<(String, Vec<u8>)>) {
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
    let paths: Vec<String> = helmets(items).map(bedrock_path).collect();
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
    use super::*;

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
