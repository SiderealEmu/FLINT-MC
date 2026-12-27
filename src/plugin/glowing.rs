//! The game's own pictures that glow for Bedrock players with Vibrant Visuals (`content.glowing-pictures` in the
//! plugin API). By itself lava does not there: Mojang's maps for it say 0.
//!
//! The picture stays as it is. Beside it goes a map that says for each pixel how much it glows, by how bright it is
//! among the others: the veins in lava do, and the darker spots between them hardly. A pack's map can only name
//! pictures of the same pack, so the picture goes into it as well, on each server from Mojang's own files.

use super::samples::{game_file, image};
use super::content::json;
use super::{GlowingPicture, PackEdition, PackFile};
use crate::skin::image::Image;
use serde_json::json as value;

/// How rough what glows is, and how rough what doesn't.
const ROUGH: [f32; 2] = [120.0, 225.0];
/// How many of the pixels, darkest first, count as not bright at all, and from how many on they are as bright as can be.
const DARK: f32 = 0.1;
const BRIGHT: f32 = 0.95;

/// The files that plugins bring for the packs, with those of the pictures that glow. One that a plugin brings itself
/// is left to it.
pub fn and_files(glowing: Vec<(String, GlowingPicture)>, mut files: Vec<(String, PackFile)>) -> Vec<(String, PackFile)> {
    for (plugin, g) in glowing {
        let path = format!("textures/{}", g.picture);
        let theirs = files.iter().any(|(_, f)| {
            f.edition == PackEdition::Bedrock && f.path.strip_prefix(&path).is_some_and(|end| [".png", ".tga", ".texture_set.json"].contains(&end))
        });
        if theirs {
            continue;
        }
        match made(&g, &|path| game_file(path)) {
            Ok(made) => files.extend(made.into_iter().map(|(path, contents)| (plugin.clone(), PackFile { edition: PackEdition::Bedrock, path, contents }))),
            Err(why) => log::warn!("plugin {plugin}: {} does not glow with Vibrant Visuals: {why}", g.picture),
        }
    }
    files
}

fn made(g: &GlowingPicture, file: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Vec<(String, Vec<u8>)>, String> {
    let path = format!("textures/{}", g.picture);
    let (end, png) = ["png", "tga"]
        .iter()
        .find_map(|end| Some((end, file(&format!("{path}.{end}"))?)))
        .ok_or("the game has no such picture, or it is not at hand")?;
    let picture = image(&png)?;
    let name = path.rsplit('/').next().unwrap_or(&path);
    let set = value!({ "format_version": "1.21.30", "minecraft:texture_set": { "color": name, "metalness_emissive_roughness": format!("{name}_glow") } });
    Ok(vec![
        (format!("{path}.{end}"), png),
        (format!("{path}_glow.png"), map(&picture, g.dark, g.bright).encode_png()),
        (format!("{path}.texture_set.json"), json(set)),
    ])
}

/// How metallic, glowing and rough each pixel is.
fn map(of: &Image, dark: u8, bright: u8) -> Image {
    let light = |p: &[u8]| 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
    let mut all: Vec<f32> = of.rgba.chunks_exact(4).map(light).collect();
    let each = all.clone();
    all.sort_by(f32::total_cmp);
    let at = |share: f32| all[((all.len() - 1) as f32 * share) as usize];
    let (low, high) = (at(DARK), at(BRIGHT));
    let mix = |a: f32, b: f32, t: f32| (a + (b - a) * t).round() as u8;
    let rgba = each.iter().flat_map(|l| {
        // (A picture of one colour glows all over.)
        let t = if high > low { ((l - low) / (high - low)).clamp(0.0, 1.0) } else { 1.0 };
        [0, mix(dark.into(), bright.into(), t * t), mix(ROUGH[1], ROUGH[0], t), 255]
    });
    Image { w: of.w, h: of.h, rgba: rgba.collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lava() -> GlowingPicture {
        GlowingPicture { picture: "blocks/lava_still".into(), dark: 4, bright: 60 }
    }

    #[test]
    fn bright_pixels_glow_and_dark_ones_hardly() {
        let mut picture = Image::new(4, 8);
        (0..32).for_each(|i| picture.set(i % 4, i / 4, [200, (i * 7) as u8, 0, 255]));
        let png = picture.encode_png();
        let made = made(&lava(), &|path| (path == "textures/blocks/lava_still.png").then(|| png.clone())).unwrap();
        assert_eq!(made[0], ("textures/blocks/lava_still.png".into(), png));
        let map = Image::decode_png(&made[1].1).unwrap();
        assert_eq!((made[1].0.as_str(), map.w, map.h), ("textures/blocks/lava_still_glow.png", 4, 8));
        assert_eq!((map.get(0, 0)[1], map.get(3, 7)[1]), (4, 60));
        assert!(map.get(0, 4)[1] > 4 && map.get(0, 4)[1] < 60);
        let set: serde_json::Value = serde_json::from_slice(&made[2].1).unwrap();
        assert_eq!(set["minecraft:texture_set"]["color"], "lava_still");
        assert_eq!(set["minecraft:texture_set"]["metalness_emissive_roughness"], "lava_still_glow");
    }

    #[test]
    fn what_a_plugin_brings_itself_stays() {
        let own = PackFile { edition: PackEdition::Bedrock, path: "textures/blocks/lava_still.png".into(), contents: vec![1] };
        let files = and_files(vec![("glow".into(), lava())], vec![("own".into(), own)]);
        assert_eq!(files.len(), 1);
        assert!(made(&lava(), &|_| None).is_err());
    }
}
