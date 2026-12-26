//! The cracks in plugin blocks that entities draw for Java clients (`java::conn::apart`).
//!
//! A client lays the cracks over the model of the block that is dug, and of these nothing is drawn.
//! So the server shows the same pictures, the game's own (or those of the player's texture pack), on
//! an entity around the block. The game darkens or lightens what lies under them, which an entity
//! can't, so they are tinted to look the same on a block of the colour this one has on the average.

use super::zip::Zip;
use crate::game::item::ItemStack;
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use serde_json::json;

/// How many pictures there are, from the first cracks to the last.
pub const STAGES: u8 = 10;

/// What an entity holds, by its `item_model`: this and the number of the picture.
const NAME: &str = "flint:cracks/";

fn name(stage: u8) -> String {
    format!("{NAME}{stage}")
}

/// Which picture an `item_model` is.
pub fn stage_of(id: &str) -> Option<usize> {
    id.strip_prefix(NAME)?.parse().ok()
}

/// The names of the models, for clients that know no item definitions.
pub fn models() -> impl Iterator<Item = String> {
    (0..STAGES).map(|stage| format!("flint:block/cracks/{stage}"))
}

/// What the pack needs for them: a cube with the same picture on each side, for each picture.
pub fn java_files(zip: &mut Zip) {
    for (stage, model) in (0..STAGES).zip(models()) {
        let sides = ["down", "up", "north", "south", "west", "east"];
        let faces: serde_json::Map<_, _> = sides.iter().map(|side| (side.to_string(), json!({ "texture": "#all", "tintindex": 0 }))).collect();
        let picture = format!("minecraft:block/destroy_stage_{stage}");
        let cube = json!({ "textures": { "all": picture, "particle": picture }, "elements": [{ "from": [0, 0, 0], "to": [16, 16, 16], "faces": faces }] });
        zip.file(&format!("assets/flint/models/block/cracks/{stage}.json"), cube.to_string().as_bytes());
        let tint = json!({ "type": "minecraft:custom_model_data", "index": 0, "default": 0xff_ffff });
        let item = json!({ "model": { "type": "minecraft:model", "model": model, "tints": [tint] } });
        zip.file(&format!("assets/flint/items/cracks/{stage}.json"), item.to_string().as_bytes());
    }
}

/// What an entity holds to be the cracks of a stage, in a tint (`tint`) for clients that can.
pub fn stack(carrier: u16, stage: u8, tint: Option<i32>) -> ItemStack {
    let mut stack = ItemStack::new(carrier, 1);
    stack.set_component("item_model", Tag::String(name(stage.min(STAGES - 1))));
    if let Some(tint) = tint {
        let mut told = Compound::new();
        told.insert("colors", Tag::IntArray(vec![tint]));
        stack.set_component("custom_model_data", Tag::Compound(told));
    }
    stack
}

/// The tint of the cracks on a block with these pictures. The game takes twice the cracks' colour
/// times the block's, so it is twice the average of what can be seen of the block.
pub fn tint<'a>(pictures: impl Iterator<Item = &'a [u8]>) -> i32 {
    let (mut sum, mut seen) = ([0u64; 3], 0u64);
    for picture in pictures.filter_map(|png| Image::decode_png(png).ok()) {
        for p in picture.rgba.chunks_exact(4).filter(|p| p[3] > 127) {
            (0..3).for_each(|i| sum[i] += p[i] as u64);
            seen += 1;
        }
    }
    if seen == 0 {
        return 0xff_ffff;
    }
    sum.into_iter().fold(0, |rgb, all| rgb << 8 | (2 * all / seen).min(255) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_tinted_as_the_game_would_darken_the_block() {
        let png = |color: [u8; 4], clear: usize| {
            let mut picture = Image::new(4, 4);
            picture.rgba.chunks_exact_mut(4).skip(clear).for_each(|p| p.copy_from_slice(&color));
            picture.encode_png()
        };
        let (red, gray) = (png([100, 10, 0, 255], 5), png([60, 60, 60, 255], 0));
        assert_eq!(tint([&red[..]].into_iter()), 0xc8_1400, "what is clear does not count");
        assert_eq!(tint([&gray[..], &gray[..]].into_iter()), 0x78_7878);
        assert_eq!(tint([&png([200, 200, 90, 255], 0)[..]].into_iter()), 0xff_ffb4);
        assert_eq!(tint([&b"no picture"[..]].into_iter()), 0xff_ffff);
    }

    #[test]
    fn a_stack_names_its_picture() {
        let of = |s: ItemStack| s.component("item_model").and_then(|t| t.as_str()).map(str::to_string).unwrap();
        assert_eq!(of(stack(5, 3, None)), "flint:cracks/3");
        assert_eq!(stage_of(&of(stack(5, 3, Some(1)))), Some(3));
        assert_eq!((stage_of("flint:cracks/x"), stage_of("gems:look/s3")), (None, None));
        assert!(stack(5, 3, None).component("custom_model_data").is_none());
    }
}
