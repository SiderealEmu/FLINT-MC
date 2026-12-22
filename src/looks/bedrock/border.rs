//! Java's world border for Bedrock players: a wall of light, drawn as large particles that lie
//! in the plane of the wall. The server puts them side by side (`conn::border`).
//!
//! A particle cannot be told how bright or what colour to be when it is put into the world, so
//! there is one for each: standing still, growing and shrinking, across x and across z, in
//! `BRIGHT` steps of brightness, and in two sizes.

use super::{Files, Sources, plain, text};
use crate::skin::image::Image;
use serde_json::json;

/// What the border is doing, as Java's colours tell (`BorderStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    Still,
    Grows,
    Shrinks,
}

const MOVES: [(Moves, &str, [u8; 3]); 3] = [(Moves::Still, "still", [0x20, 0xA0, 0xFF]), (Moves::Grows, "grows", [0x40, 0xFF, 0x80]), (Moves::Shrinks, "shrinks", [0xFF, 0x30, 0x30])];

/// How bright a wall can be.
const BRIGHT: [f64; 5] = [0.92, 0.68, 0.46, 0.27, 0.12];
/// The pieces: so many blocks wide and high.
pub const WIDE: f64 = 16.0;
pub const SLIM: f64 = 2.0;
/// The picture repeats every so many blocks, and runs through once in so many seconds.
const REPEATS: f64 = 2.0;
const RUNS: f64 = 3.0;
/// Seconds a piece takes to appear while the one before it goes.
const FADE: f64 = 0.5;

impl Moves {
    /// After how many ticks the next pieces have to come. A wall that moves is told more often,
    /// for its pieces stand still.
    pub fn every(self) -> u32 {
        if self == Moves::Still { (RUNS * 20.0) as u32 } else { 10 }
    }
}

/// The step of brightness of a wall `distance` blocks away for a player who sees `view` blocks
/// far (`WorldBorderRenderer.extract`). None: too dark to see.
pub fn bright(distance: f64, view: f64) -> Option<usize> {
    let alpha = (1.0 - distance / view).clamp(0.0, 1.0).powi(4);
    let near = |i: &usize| (BRIGHT[*i] - alpha).abs();
    (alpha > 0.05).then(|| (0..BRIGHT.len()).min_by(|a, b| near(a).total_cmp(&near(b))))?
}

/// The particle for one piece. `axis`: the one across the wall, 0 for x and 2 for z.
pub fn piece(moves: Moves, axis: usize, bright: usize, slim: bool) -> String {
    let how = MOVES.iter().find(|m| m.0 == moves).map_or("", |m| m.1);
    format!("flint:border_{how}_{}{bright}{}", if axis == 0 { 'x' } else { 'z' }, if slim { "_slim" } else { "" })
}

pub fn files(from: &Sources) -> Result<Files, String> {
    let tile = plain(&(from.texture)("misc/forcefield")?)?;
    let side = tile.w;
    if side == 0 || tile.h != side {
        return Err("the border's picture is not square".into());
    }
    // Enough of it side by side for a wide piece, and one more to run through.
    let across = (WIDE / REPEATS) as u32;
    let mut sheet = Image::new(side * (across + 1), side * (across + 1));
    for i in 0..(across + 1) * (across + 1) {
        sheet.blit(&tile, [0, 0, side, side], [i % (across + 1) * side, i / (across + 1) * side, side, side], false);
    }
    let mut files: Files = vec![("textures/flint/particle/border.png".into(), sheet.encode_png())];
    for (moves, _, rgb) in MOVES {
        for axis in [0, 2] {
            for (step, alpha) in BRIGHT.into_iter().enumerate() {
                for slim in [false, true] {
                    let id = piece(moves, axis, step, slim);
                    let stays = moves.every() as f64 / 20.0;
                    // A moving wall's pieces are too short-lived to let the picture run.
                    let run = if moves == Moves::Still { json!(format!("{side} * math.mod(variable.particle_age / {RUNS:?}, 1)")) } else { json!(0) };
                    let fade = FADE.min(stays);
                    let shows = format!("{alpha} * math.min(1, math.min(variable.particle_age / {fade:?}, ({:?} - variable.particle_age) / {fade:?}))", stays + fade);
                    let width = if slim { SLIM } else { WIDE };
                    let [r, g, b] = rgb.map(|c| (c as f64 / 255.0 * 1000.0).round() / 1000.0);
                    let mut v = super::effect(
                        id.trim_start_matches("flint:"),
                        "border",
                        json!({
                            "minecraft:emitter_rate_instant": { "num_particles": 1 },
                            "minecraft:emitter_lifetime_once": { "active_time": stays + fade },
                            "minecraft:emitter_shape_point": {},
                            "minecraft:particle_lifetime_expression": { "max_lifetime": stays + fade },
                            "minecraft:particle_initial_speed": 0,
                            "minecraft:particle_motion_dynamic": {},
                            "minecraft:particle_appearance_billboard": {
                                "size": [width / 2.0, WIDE / 2.0],
                                "facing_camera_mode": if axis == 0 { "emitter_transform_yz" } else { "emitter_transform_xy" },
                                "uv": {
                                    "texture_width": sheet.w,
                                    "texture_height": sheet.h,
                                    "uv": [run, run],
                                    "uv_size": [side as f64 * width / REPEATS, side * across],
                                },
                            },
                            "minecraft:particle_appearance_tinting": { "color": [r, g, b, shows] },
                        }),
                    );
                    v["particle_effect"]["description"]["basic_render_parameters"]["material"] = json!("particles_add");
                    files.push((format!("particles/{}.json", id.replace(':', "_")), text(v)));
                }
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_is_brighter_the_nearer_it_is() {
        let steps: Vec<_> = [0.0, 20.0, 40.0, 60.0, 159.0, 500.0].map(|d| bright(d, 160.0)).into();
        assert_eq!(steps, [Some(0), Some(1), Some(3), Some(4), None, None]);
        assert_eq!(bright(-3.0, 160.0), Some(0));
        assert_eq!(piece(Moves::Shrinks, 0, 1, true), "flint:border_shrinks_x1_slim");
    }
}
