//! Liquids of plugins' own (`Shape::Fluid`): what a plugin may say of one, how it is drawn on both
//! editions, and the picture of its bucket.
//!
//! To the game such a block has the states of vanilla's water (`data::blocks`), and it flows as
//! water does (`game::fluid::Own`, `sim::fluids`). A client draws only its own water and lava as
//! liquids, so to both editions it is a box with the picture on it, as high as the liquid stands
//! there. Its surface has steps where vanilla's slopes.
//!
//! Where it fills its place there is water inside that box: the client then lets its player swim,
//! hold their breath and float. On Java the box is on a state that has water in it
//! (`data::java_blocks`), on Bedrock the water is a second block in the same place
//! (`world::encode::bedrock_water_layer`).

use super::models::{Element, Face, FaceTex};
use super::{BlockLook, BlockShape, BlockTurn, CustomBlock};
use crate::data::blocks::{COVERED, Shape};
use crate::skin::image::Image;

/// How high one is drawn that fills its place but for the top, in sixteenths. The water in it is
/// 14.22 high on both editions.
const STILL: f32 = 14.5;

/// The heights a liquid is drawn at: the first is that of a source with nothing on top.
pub const HEIGHTS: usize = 9;

/// Which of its heights a state has, by its place among the states.
pub fn height(state: usize) -> usize {
    match Shape::Fluid.says(state, "level") {
        "0" => 0,
        // (What falls fills its place, and so does what has more of it on top.)
        COVERED => 8,
        level => level.parse::<usize>().unwrap_or(8).min(8),
    }
}

/// The first state of each height.
pub fn states() -> impl Iterator<Item = usize> {
    (0..HEIGHTS).map(|h| Shape::Fluid.with(0, "level", &h.to_string()))
}

/// One of the heights, in sixteenths of a block.
pub fn sixteenths(height: usize) -> f32 {
    match height {
        0 => STILL,
        1..=7 => (8 - height) as f32 * 16.0 / 9.0,
        _ => 16.0,
    }
}

/// The box it is drawn as. Its pictures: 0 for the sides and the underside, 1 for the surface.
pub fn elements(height: usize) -> Vec<Element> {
    let (from, to) = ([0.0; 3], [16.0, sixteenths(height), 16.0]);
    let faces = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East];
    let faces = faces.map(|face| (face, FaceTex { key: (face == Face::Up) as usize, uv: face.default_uv(from, to), rotation: 0 }));
    vec![Element { from, to, rotation: None, faces: faces.to_vec() }]
}

/// The name of its geometry on Bedrock and that of the file (with one `_`, as `doors` has it).
pub fn geometry(height: usize) -> String {
    format!("flint_liquid{height}")
}

/// The folder of its model of a height in the Java pack.
pub fn java_folder(height: usize) -> String {
    if height == 0 { String::new() } else { format!("liquid_{height}/") }
}

/// What is wrong with a block as a liquid, if it is one and anything is.
pub fn problem(b: &CustomBlock) -> Option<String> {
    let f = b.fluid.as_ref()?;
    let names = super::content::names_something;
    let other_sides = [&b.bottom, &b.front, &b.back, &b.left, &b.right];
    let why = if b.plant.is_some() || b.growth.is_some() || b.sapling.is_some() || b.decays {
        "neither a plant nor leaves, and does not grow"
    } else if b.shape != BlockShape::Cube || b.model.is_some() {
        "drawn as high as it stands: it has no `shape` and no model"
    } else if b.turns != BlockTurn::Fixed {
        "the same from all sides: it cannot turn"
    } else if !b.properties.is_empty() {
        "without properties of its own: its level is one of the game's"
    } else if b.holds.is_some() || b.keeps_data || b.emits_redstone {
        "nothing that holds items or data, or gives off redstone"
    } else if b.look == BlockLook::Unseen {
        "seen: give it a picture and any other `look`"
    } else if other_sides.iter().any(|p| p.is_some()) {
        "drawn with one picture, and another for its surface (`top`), only"
    } else {
        return match f.hardens.iter().find(|m| !names(&m.with) || !names(m.makes.split('[').next().unwrap_or_default())) {
            _ if !(1..=1200).contains(&f.pace) => Some("a liquid flows on after 1 to 1200 ticks (water after 5, lava after 30)".into()),
            _ if f.reach > 7 => Some("a liquid flows 0 to 7 blocks far (water 7, lava 3)".into()),
            Some(m) => Some(format!("where it meets \"{}\" it makes \"{}\": both are ids, such as minecraft:lava and minecraft:obsidian", m.with, m.makes)),
            None => None,
        };
    };
    Some(format!("a liquid is {why}"))
}

/// The name of its bucket.
pub fn bucket_name(b: &CustomBlock) -> Option<String> {
    let name = b.fluid.as_ref()?.bucket_name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    Some(name.map_or_else(|| format!("{} Bucket", b.display_name.trim()), str::to_string))
}

/// A bucket, where the liquid in it is `L` and its edge `l`.
const BUCKET: [&[u8; 16]; 16] = [
    b"................",
    b"................",
    b"....kkkkkkkk....",
    b"..kkwwwwwwwwkk..",
    b".kwwllllllllwgk.",
    b".kwlLLLLLLLLlgk.",
    b".kwwllllllllggk.",
    b".kwwwwggggggsgk.",
    b"..kwwwgggggssk..",
    b"..kwwwgggggssk..",
    b"..kkwwggggsskk..",
    b"...kwwggggssk...",
    b"...kwwggggssk...",
    b"...kkwgggsskk...",
    b".....kkkkkk.....",
    b"................",
];

/// The picture of its bucket where it has none of its own: a pail with something of the liquid's
/// colour in it.
pub fn bucket(texture: &[u8]) -> Vec<u8> {
    let seen: Vec<[u64; 3]> = Image::decode_png(texture)
        .map_or_else(|_| Vec::new(), |i| i.rgba)
        .chunks_exact(4)
        .filter(|px| px[3] > 127)
        .map(|px| [px[0] as u64, px[1] as u64, px[2] as u64])
        .collect();
    let many = seen.len().max(1) as u64;
    let mean: [u8; 3] = std::array::from_fn(|c| (seen.iter().map(|px| px[c]).sum::<u64>() / many) as u8);
    let mut out = Image::new(16, 16);
    for (px, what) in out.rgba.chunks_exact_mut(4).zip(BUCKET.iter().flat_map(|row| row.iter())) {
        let rgb = match what {
            b'k' => [52, 54, 60],
            b'w' => [216, 219, 224],
            b'g' => [158, 163, 172],
            b's' => [112, 117, 128],
            b'L' => mean,
            b'l' => mean.map(|v| (v as u16 * 3 / 4) as u8),
            _ => continue,
        };
        px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    out.encode_png()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The less there is of it the lower it is drawn, and always above the water inside it.
    #[test]
    fn heights_go_down_with_the_level() {
        let of = |level: &str| sixteenths(height(Shape::Fluid.with(0, "level", level)));
        assert_eq!((of("0"), of("8"), of(COVERED)), (14.5, 16.0, 16.0));
        for level in 1..=7 {
            let (here, next) = (of(&level.to_string()), of(&(level + 1).to_string()));
            assert!(here > next || level == 7, "{level}: {here} {next}");
            assert!(here < STILL && here > 1.0);
        }
        assert_eq!(states().map(height).collect::<Vec<_>>(), (0..HEIGHTS).collect::<Vec<_>>());
        for h in 0..HEIGHTS {
            let box_ = &elements(h)[0];
            assert_eq!((box_.to[1], box_.faces.len(), box_.faces.iter().filter(|(_, t)| t.key == 1).count()), (sixteenths(h), 6, 1));
        }
    }

    /// The bucket has the liquid's own colour in it, whatever the size of its picture.
    #[test]
    fn a_bucket_has_the_colour_of_what_is_in_it() {
        for side in [16, 64] {
            let icon = Image::decode_png(&bucket(&super::super::content::tests::png(side, [240, 160, 20, 255]))).unwrap();
            let at = |x: usize, y: usize| <[u8; 4]>::try_from(&icon.rgba[(y * 16 + x) * 4..][..4]).unwrap();
            assert_eq!((icon.w, icon.h, at(7, 5), at(0, 0), at(5, 4)), (16, 16, [240, 160, 20, 255], [0; 4], [180, 120, 15, 255]));
        }
    }
}
