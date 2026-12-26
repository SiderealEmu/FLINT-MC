//! Heads with a skin of their own for Bedrock players.
//!
//! Java's game draws any skin on a player's head that stands on a block or hangs on a wall
//! (`player_head` with a `profile`): the heads of friends, and all the small globes, sandwiches and
//! lamps that people decorate with. Bedrock's block has one face only. So the nearest ones get a
//! stand-in, as Geyser does it: a player who is nothing but a head, a little larger than the block's,
//! which stays below with its outline, its cracks and its sound. Nobody can click on the stand-in.
//!
//! `conn::heads` has which of them a client is shown.

use super::skin::Skin;
use crate::data::blocks::registry;
use crate::skin::image::Image;

/// How many a client is shown at most, and how far away (Geyser's numbers).
pub const MOST: usize = 128;
pub const FAR: f64 = 32.0;

/// A player is drawn at 15/16 of what its model says, and this is a little more than the block then.
pub const SCALE: f32 = 1.08;

const PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.customskull"}}"#;
/// The head of a player and what they wear over it, standing on the ground.
const MODEL: &str = r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.humanoid.customskull","texture_width":64,"texture_height":64,"visible_bounds_width":2,"visible_bounds_height":1,"visible_bounds_offset":[0,0,0]},"bones":[{"name":"head","pivot":[0,24,0],"cubes":[{"origin":[-4,0,-4],"size":[8,8,8],"uv":[0,0]}]},{"name":"hat","parent":"head","pivot":[0,24,0],"cubes":[{"origin":[-4,0,-4],"size":[8,8,8],"inflate":0.5,"uv":[32,0]}]}]}]}"#;

/// A skin (64x64) of which only the head is there. `id`: the same for the same picture.
pub fn skin(image: &Image, id: &str) -> Skin {
    let mut head = Image::new(64, 64);
    (0..16).for_each(|y| (0..64).for_each(|x| head.set(x, y, image.get(x * image.w / 64, y * image.h / 64))));
    let whole = Skin::from_java(&head, false, None, &format!("flint-head-{id}"));
    Skin { patch: PATCH.into(), geometry: MODEL.into(), ..whole }
}

/// Whether a block is a player's head.
pub fn is_head(state: u16) -> bool {
    let r = registry();
    matches!(r.block_of(state).name, "player_head" | "player_wall_head") && !r.is_custom(state)
}

/// Where the stand-in for a head in the block at `pos` stands, and which way it looks.
pub fn place(state: u16, pos: [i32; 3]) -> ([f32; 3], f32) {
    let r = registry();
    let [x, y, z] = pos.map(|v| v as f32);
    // (A little into the ground, or the block's own shows below.)
    let (x, y, z) = (x + 0.5, y - 0.01, z + 0.5);
    let wall = |x: f32, z: f32, yaw: f32| ([x, y + 0.25, z], yaw);
    match r.prop(state, "facing") {
        Some("north") => wall(x, z + 0.24, 180.0),
        Some("south") => wall(x, z - 0.24, 0.0),
        Some("west") => wall(x + 0.24, z, 90.0),
        Some(_) => wall(x - 0.24, z, 270.0),
        None => {
            let turned: f32 = r.prop(state, "rotation").and_then(|n| n.parse().ok()).unwrap_or(0.0);
            ([x, y, z], (180.0 + turned * 22.5) % 360.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skin_of_a_head_only() {
        let mut whole = Image::new(64, 64);
        (0..64).for_each(|y| (0..64).for_each(|x| whole.set(x, y, [x as u8, y as u8, 7, 255])));
        let head = skin(&whole, "a");
        assert_eq!((head.image.get(9, 9), head.image.get(40, 15), head.image.get(9, 16)), ([9, 9, 7, 255], [40, 15, 7, 255], [0; 4]));
        let model: serde_json::Value = serde_json::from_slice(&head.geometry).unwrap();
        let patch: serde_json::Value = serde_json::from_slice(&head.patch).unwrap();
        assert_eq!(model["minecraft:geometry"][0]["description"]["identifier"], patch["geometry"]["default"]);
        // What is told of it is as short as a head: a few hundred of them cross any connection.
        assert!(head.encoded().unwrap().pressed().len() < 3000, "{}", head.encoded().unwrap().pressed().len());
    }

    #[test]
    fn heads_look_where_the_blocks_do() {
        let state = |text: &str| {
            let (name, says) = text.trim_end_matches(']').split_once('[').unwrap_or((text, ""));
            registry().state(name, |key| says.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v)).unwrap()
        };
        // A player who looks south sets down a head that looks back at them, to the north.
        assert_eq!(place(state("player_head[rotation=0]"), [1, 64, -3]), ([1.5, 63.99, -2.5], 180.0));
        assert_eq!(place(state("player_head[rotation=4]"), [0, 0, 0]).1, 270.0);
        assert_eq!(place(state("player_head[rotation=10]"), [0, 0, 0]).1, 45.0);
        let (at, yaw) = place(state("player_wall_head[facing=east]"), [0, 0, 0]);
        assert!((at[0] - 0.26).abs() < 1e-6 && (at[1] - 0.24).abs() < 1e-6 && at[2] == 0.5 && yaw == 270.0);
        assert!(is_head(state("player_head")) && !is_head(state("zombie_head")) && !is_head(0));
    }
}
