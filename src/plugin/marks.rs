//! Plugins' icons as marks on the locator bar (`server.set-mark`), in both editions' packs.
//!
//! Java draws a mark by a "waypoint style", which names pictures of the interface, each 9 by 9
//! pixels of it whatever its own size. Bedrock is told the path of a picture. Both draw it square,
//! so an icon narrower than it is tall gets clear room on its sides.

use super::content::{Icon, json, split};
use crate::skin::image::Image;

fn square(png: &[u8]) -> Option<Vec<u8>> {
    let img = Image::decode_png(png).ok()?;
    if img.w == img.h {
        return Some(png.to_vec());
    }
    let side = img.w.max(img.h);
    let mut out = Image::new(side, side);
    out.blit(&img, [0, 0, img.w, img.h], [(side - img.w) / 2, (side - img.h) / 2, img.w, img.h], false);
    Some(out.encode_png())
}

/// The picture of an icon in the Bedrock pack.
pub fn bedrock_texture(id: &str) -> String {
    let (ns, name) = split(id);
    format!("textures/flint/marks/{ns}/{name}")
}

/// The files of the Java pack: for the mark `gems:coin` the style of that name and its picture.
pub(super) fn java_files(icons: &[Icon], pictures: &[&[u8]]) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    for (icon, png) in icons.iter().zip(pictures) {
        let (ns, name) = split(&icon.id);
        let Some(png) = square(png) else { continue };
        files.push((format!("assets/{ns}/waypoint_style/{name}.json"), json(serde_json::json!({ "sprites": [icon.id] }))));
        files.push((format!("assets/{ns}/textures/gui/sprites/hud/locator_bar_dot/{name}.png"), png));
    }
    files
}

pub(super) fn bedrock_files(icons: &[Icon], pictures: &[&[u8]]) -> Vec<(String, Vec<u8>)> {
    icons.iter().zip(pictures).filter_map(|(icon, png)| Some((format!("{}.png", bedrock_texture(&icon.id)), square(png)?))).collect()
}
