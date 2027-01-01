//! Grass, flowers and other small plants bend in the wind (`content.plants-in-wind` in the plugin API), for
//! players of both editions with nothing installed: the game's own (`data::plants`) and those of plugins.
//!
//! As with leaves (`plugin::leaves`), what moves is the picture on the block. A plant's root stays where it is,
//! and the higher a row of the picture, the further it is pushed aside, by as much on one side as on the other
//! over a round, with one gust in it. Every pixel keeps its colour: at rest it is the game's own picture, drawn
//! four times as fine.
//!
//! The leans of a round come again and again, so each is in the picture once, and a list says in which order
//! they are shown. Java's own pictures stay as they are, for items and flower pots: the models of the plants
//! are pointed at the ones that move. Nothing of Mojang's is part of Flint or of a plugin (see `leaves`).

use super::content::json;
use super::moving::{self, Tiles};
use super::{CustomBlock, PlantSway, PictureMoves};
use crate::data::plants::{BEHIND, BUSH, FLOWER, GRASS, Kind, PLANTS};
use crate::skin::image::Image;
use parking_lot::Mutex;
use serde_json::{Value, json as value};
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Steps in a round.
const STEPS: usize = 80;
/// How wide a picture is at least, in pixels, so that plants can lean by less than one of the game's.
const FINE: u32 = 64;
/// How finely leans are told apart, in parts of a 16th of a block, and how many of them a picture holds. (With
/// more of them, they are told apart less finely.)
const PARTS: f32 = 8.0;
const LEANS: usize = 40;

/// How far the tip of grass leans at each step of a round, in 16ths of a block.
fn leans(kind: &Kind, reach: f32) -> impl Iterator<Item = f32> {
    let by = kind.reach * reach;
    (0..STEPS).map(move |i| {
        let t = (i as f32 / STEPS as f32 + kind.late).fract();
        let gust = (-((t - 0.45) / 0.11).powi(2)).exp();
        by * (0.8 * (TAU * 2.0 * t).sin() + 0.45 * (TAU * 3.0 * t + 1.0).sin() + gust * (1.4 + 0.5 * (TAU * 9.0 * t).sin()))
    })
}

/// The leans a round needs, each once, and which of them each step shows.
fn round(kind: &Kind, reach: f32) -> (Vec<f32>, Vec<u16>) {
    let mut parts = PARTS;
    loop {
        let steps: Vec<i32> = leans(kind, reach).map(|l| (l * parts).round() as i32).collect();
        let mut once = steps.clone();
        once.sort_unstable();
        once.dedup();
        if once.len() <= LEANS {
            let order = steps.iter().map(|s| once.binary_search(s).unwrap_or(0) as u16).collect();
            return (once.iter().map(|&s| s as f32 / parts).collect(), order);
        }
        parts /= 2.0;
    }
}

/// A picture that carries how it bends. None: it is not square, or too large.
fn bent(png: &[u8], kind: &Kind, said: PlantSway) -> Option<Vec<u8>> {
    let picture = Image::decode_png(png).ok().filter(|p| p.w == p.h && p.w > 0)?;
    let finer = FINE.div_ceil(picture.w);
    let side = picture.w * finer;
    let (all, order) = round(kind, said.reach);
    let high = side * all.len() as u32;
    if high > moving::MAX_HEIGHT {
        return None;
    }
    let mut rgba = Vec::with_capacity((side * high * 4) as usize);
    for lean in all {
        for row in 0..side {
            let over_root = (kind.from + 1.0 - row as f32 / side as f32) / kind.height;
            let aside = lean * over_root.powf(1.4) * picture.w as f32 / 16.0;
            for column in 0..side {
                let from = ((column as f32 + 0.5) / finer as f32 - aside).floor();
                // (What is pushed over the edge is gone, and nothing comes in from the other side.)
                let inside = (0.0..picture.w as f32).contains(&from);
                rgba.extend(if inside { picture.get(from as u32, row / finer) } else { [0; 4] });
            }
        }
    }
    let column = Image { w: side, h: high, rgba }.encode_png();
    Some(moving::carry(png, &column, &moves(said, order)))
}

fn moves(said: PlantSway, order: Vec<u16>) -> PictureMoves {
    PictureMoves { ticks: (said.seconds * 20.0 / STEPS as f32).round().max(1.0) as u16, blend: false, order }
}

/// All of the game's plants that bend.
pub struct Plants {
    /// In the order of `PLANTS`.
    pictures: Vec<Vec<u8>>,
    /// Java's models, by their names, with the pictures that move.
    models: Vec<(String, Vec<u8>)>,
    said: PlantSway,
}

/// What a plugin says of it, if nothing is wrong with that.
pub fn said(plugin: &str, said: PlantSway) -> Option<PlantSway> {
    if (0.0..=4.0).contains(&said.reach) && (4.0..=60.0).contains(&said.seconds) {
        return Some(said);
    }
    log::error!("plugin {plugin}: plants do not move in the wind: `reach` must be from 0 to 4 and `seconds` from 4 to 60");
    None
}

/// Make the pictures of the game's plants, from Mojang's. None (with a word in the log) when those cannot be had.
pub fn make(plugin: &str, said: PlantSway) -> Option<Arc<Plants>> {
    // (The packs are made again whenever a plugin is loaded again.)
    static LAST: Mutex<Option<Arc<Plants>>> = Mutex::new(None);
    let mut last = LAST.lock();
    let same = |p: &&Arc<Plants>| (p.said.reach, p.said.seconds) == (said.reach, said.seconds);
    if let Some(same) = last.as_ref().filter(same) {
        return Some(same.clone());
    }
    match from(said, &crate::vanilla::client::texture, &crate::vanilla::client::models) {
        Ok(made) => {
            *last = Some(Arc::new(made));
            last.clone()
        }
        Err(e) => {
            log::warn!("plugin {plugin}: plants do not move in the wind, as the game's pictures of them are not at hand: {e}");
            None
        }
    }
}

type Models<'a> = &'a dyn Fn() -> Result<Vec<(String, String)>, String>;

fn from(said: PlantSway, texture: &dyn Fn(&str) -> Result<Vec<u8>, String>, models: Models) -> Result<Plants, String> {
    let one = |(name, _, kind): &(&str, &str, Kind)| bent(&texture(&format!("block/{name}"))?, kind, said).ok_or_else(|| format!("{name} is no square picture"));
    let pictures = PLANTS.iter().map(one).collect::<Result<_, String>>()?;
    let models = models()?.iter().filter_map(|(name, model)| Some((name.clone(), pointed(name, model)?))).collect();
    Ok(Plants { pictures, models, said })
}

/// The model of a plant, with the pictures that move. None for one that has none of them.
fn pointed(name: &str, model: &str) -> Option<Vec<u8>> {
    if name.strip_prefix("block/")?.starts_with("potted_") {
        return None;
    }
    let mut model: Value = serde_json::from_str(model).ok()?;
    let any = !point(&mut model, &BTreeSet::new()).is_empty();
    any.then(|| json(model))
}

/// Point the pictures of plants in a model at the ones that move, but for these. Which ones it has.
fn point(model: &mut Value, but: &BTreeSet<&str>) -> Vec<&'static str> {
    let mut all = Vec::new();
    for picture in model.get_mut("textures").and_then(Value::as_object_mut).into_iter().flat_map(|t| t.values_mut()) {
        let Some(of) = picture.as_str().and_then(|p| p.strip_prefix("minecraft:").unwrap_or(p).strip_prefix("block/")) else { continue };
        if let Some((name, ..)) = PLANTS.iter().find(|p| p.0 == of && !but.contains(of)) {
            *picture = format!("flint:block/plant/{name}").into();
            all.push(*name);
        }
    }
    all
}

/// The plants of plugins bend too, but for those that move in a way of their own and those drawn with a model.
pub fn plugins(blocks: &mut [(String, CustomBlock)], said: PlantSway) {
    for (_, b) in blocks.iter_mut().filter(|(_, b)| b.moves.is_none()) {
        let Some(plant) = &b.plant else { continue };
        let kind = match () {
            _ if plant.tall => Kind::lower(1.2),
            _ if b.sapling.is_some() => BUSH,
            _ if b.growth.is_some() => GRASS,
            _ => FLOWER,
        };
        let mut bend = |png: &mut Vec<u8>, kind: &Kind| {
            if let Some(made) = bent(png, kind, said) {
                *png = made;
                b.moves = Some(moves(said, Vec::new()));
            }
        };
        bend(&mut b.texture, &kind);
        if let Some(top) = b.top.as_mut().filter(|_| plant.tall) {
            bend(top, &Kind::upper(kind.reach));
        }
        b.properties.iter_mut().flat_map(|p| &mut p.values).filter_map(|v| v.texture.as_mut()).for_each(|png| bend(png, &kind));
    }
}

/// The picture of the game's that this one is at rest, or itself.
pub fn at_rest(picture: &str) -> std::borrow::Cow<'_, str> {
    picture.strip_prefix("flint:block/plant/").map_or(picture.into(), |name| format!("minecraft:block/{name}").into())
}

/// Where Java's pack has the moving picture of a plant.
fn moving_path(name: &str) -> String {
    format!("assets/flint/textures/block/plant/{name}.png")
}

/// What Java is told of how a plant's picture moves.
fn how(kind: &Kind, m: &moving::Moving) -> Vec<u8> {
    let mut how = value!({ "animation": { "frametime": m.ticks, "frames": m.steps() } });
    if kind.thin {
        how["texture"] = value!({ "mipmap_strategy": "strict_cutout" });
    }
    json(how)
}

impl Plants {
    /// Models that packs and plugins have with a plant of the game's in them (three poppies on one block) bend as well: they are
    /// pointed at the pictures that move. Not pots and items, and not a plant that somebody repaints. The pictures come along
    /// for `block_looks` and `item_looks`, which make Bedrock's from what they find here; take those paths out again after them,
    /// as `java_files` has them too.
    pub fn in_packs(&self, files: &mut BTreeMap<String, Vec<u8>>) -> Vec<String> {
        let repainted: BTreeSet<&str> = PLANTS.iter().map(|p| p.0).filter(|name| files.contains_key(&format!("assets/minecraft/textures/block/{name}.png"))).collect();
        let mut used = BTreeSet::new();
        for (path, text) in files.iter_mut() {
            let Some((_, model)) = path.strip_prefix("assets/").and_then(|p| p.split_once("/models/")) else { continue };
            if !path.ends_with(".json") || model.starts_with("item/") || model.contains("potted_") {
                continue;
            }
            let Some(mut model) = serde_json::from_slice::<Value>(text).ok().filter(|m| m["textures"].is_object()) else { continue };
            let here = point(&mut model, &repainted);
            if !here.is_empty() {
                *text = json(model);
                used.extend(here);
            }
        }
        let mut lent = Vec::new();
        for ((name, _, kind), png) in PLANTS.iter().zip(&self.pictures).filter(|((name, ..), _)| used.contains(name)) {
            let Some(m) = moving::of(png) else { continue };
            let path = moving_path(name);
            let told = format!("{path}.mcmeta");
            files.insert(told.clone(), how(kind, &m));
            files.insert(path.clone(), m.column.to_vec());
            lent.extend([path, told]);
        }
        lent
    }

    /// `has`: whether a plugin's own files have one of this name. (Whoever repaints a plant wants to see that.)
    pub fn java_files(&self, zip: &mut super::zip::Zip, has: impl Fn(&str) -> bool) {
        for ((name, _, kind), png) in PLANTS.iter().zip(&self.pictures) {
            if let Some(m) = moving::of(png) {
                let path = moving_path(name);
                zip.file(&path, m.column);
                zip.file(&format!("{path}.mcmeta"), &how(kind, &m));
            }
        }
        for (name, model) in &self.models {
            let at = format!("assets/minecraft/models/{name}.json");
            if !has(&at) && !has(&format!("assets/minecraft/textures/{name}.png")) {
                zip.file(&at, model);
            }
        }
    }

    /// `has`: as above.
    pub fn bedrock_files(&self, has: impl Fn(&str) -> bool, tiles: &mut Tiles, files: &mut Vec<(String, Vec<u8>)>) {
        let theirs = |java: &str| {
            let path = super::repaint::on_bedrock(&format!("block/{java}"));
            path.is_some_and(|path| ["png", "tga"].iter().any(|end| has(&format!("textures/{path}.{end}"))))
        };
        // (A list has to be whole.)
        let kept: BTreeSet<&str> = PLANTS.iter().filter(|(name, ..)| theirs(name)).map(|(_, tile, _)| *tile).collect();
        let mut lists: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for ((name, tile, _), png) in PLANTS.iter().zip(&self.pictures) {
            let Some(m) = moving::of(png) else { continue };
            if kept.contains(tile) {
                continue;
            }
            let path = format!("textures/blocks/flint/plant/{name}");
            let list = lists.entry(tile).or_default();
            tiles.moving.push(value!({
                "flipbook_texture": path, "atlas_tile": tile, "atlas_index": list.len(),
                "ticks_per_frame": m.ticks, "frames": m.steps(), "blend_frames": false,
            }));
            let shine = value!({ "format_version": "1.21.30", "minecraft:texture_set": { "color": name, "metalness_emissive_roughness_subsurface": super::leaves::SHINE } });
            files.push((format!("{path}.png"), m.column.to_vec()));
            files.push((format!("{path}.texture_set.json"), json(shine)));
            list.push(path);
        }
        for (tile, mut list) in lists {
            if tile == BEHIND.0 {
                list.push(BEHIND.1.into());
            }
            tiles.named.insert(tile.into(), value!({ "textures": list }));
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::plugin::content::tests::block;

    const SAID: PlantSway = PlantSway { reach: 1.0, seconds: 8.0 };

    /// A picture whose pixels are all different, with a clear one.
    fn picture() -> Vec<u8> {
        let mut i = Image::new(16, 16);
        (0..256).for_each(|p| i.set(p % 16, p / 16, [p as u8, 200, 3, if p == 7 { 0 } else { 255 }]));
        i.encode_png()
    }

    pub fn made() -> Plants {
        let models = || {
            let model = |name: &str, picture: &str| (name.to_string(), format!(r#"{{ "parent": "minecraft:block/cross", "textures": {{ "a": "{picture}", "b": "block/stone" }} }}"#));
            Ok(vec![model("block/poppy", "minecraft:block/poppy"), model("block/potted_poppy", "minecraft:block/poppy"), model("item/poppy", "block/poppy"), model("block/fern", "block/fern"), model("block/stone", "block/stone")])
        };
        from(SAID, &|_| Ok(picture()), &models).unwrap()
    }

    /// How far each row of a picture is pushed aside, in parts of 64, by its first pixel that is not clear.
    fn pushed(picture: &Image) -> Vec<i32> {
        let row = |y: u32| (1..64).find(|&x| picture.get(x, y)[3] == 255 && picture.get(x, y) != picture.get(x - 1, y) && picture.get(x, y)[0] % 16 > 0).map(|x| x as i32 - (picture.get(x, y)[0] % 16) as i32 * 4);
        (0..64).filter_map(row).collect()
    }

    #[test]
    fn roots_stay_and_tips_sway() {
        for (kind, count, most) in [(GRASS, 21, 5), (FLOWER, 18, 4), (BUSH, 10, 2), (Kind::upper(1.8), 33, 9)] {
            let png = bent(&picture(), &kind, SAID).unwrap();
            assert_eq!(*moving::still(&png), *picture(), "items show the game's own");
            let m = moving::of(&png).unwrap();
            assert_eq!((m.ticks, m.steps().len(), m.pictures().len()), (2, STEPS, count));
            let widest = m.pictures().iter().map(|p| pushed(p).iter().map(|d| d.abs()).max().unwrap()).max().unwrap();
            assert!((most..=most + 1).contains(&widest), "{kind:?} {widest}");
            // The last rows, next to the ground, stand still, but for the upper half of a tall one.
            let foot = |p: &Image| (0..64).all(|x| p.get(x, 63) == [240 + x as u8 / 4, 200, 3, 255]);
            assert_eq!(m.pictures().iter().all(foot), kind.from == 0.0);
        }
        // Both halves of a tall one lean by the same where they meet.
        let at = |kind: Kind, row: f32| (kind.from + 1.0 - row) / kind.height;
        assert_eq!(at(Kind::lower(1.0), 0.0), at(Kind::upper(1.0), 1.0));
        assert_eq!(round(&Kind::lower(1.8), 1.0), round(&Kind::upper(1.8), 1.0));
    }

    #[test]
    fn however_far_they_go_a_phone_can_hold_the_picture() {
        for reach in [0.0, 0.3, 4.0] {
            let (all, order) = round(&Kind::lower(1.8), reach);
            assert!(all.len() <= LEANS && order.len() == STEPS && order.iter().all(|&i| (i as usize) < all.len()));
        }
        assert_eq!(round(&GRASS, 0.0).0, [0.0]);
        let sized = |side: u32| bent(&Image::new(side, side).encode_png(), &GRASS, SAID).map(|p| Image::decode_png_within(moving::of(&p).unwrap().column, 4096).unwrap().w);
        assert_eq!([sized(16), sized(32), sized(24), sized(128), sized(256)], [Some(64), Some(64), Some(72), Some(128), None]);
        assert!(bent(&Image::new(16, 32).encode_png(), &GRASS, SAID).is_none());
        assert!(said("a", SAID).is_some());
        assert!([(f32::NAN, 8.0), (5.0, 8.0), (1.0, 1.0)].iter().all(|&(reach, seconds)| said("a", PlantSway { reach, seconds }).is_none()));
    }

    #[test]
    fn both_packs_get_them() {
        let plants = made();
        let mut zip = crate::plugin::zip::Zip::new();
        plants.java_files(&mut zip, |path| path == "assets/minecraft/textures/block/fern.png");
        let names = zip.files().clone();
        let models: Vec<&String> = names.iter().filter(|n| n.contains("/models/")).collect();
        assert_eq!(models, ["assets/minecraft/models/block/poppy.json"], "not in a pot, not as an item, and not what a plugin repaints");
        assert!(!names.iter().any(|n| n.starts_with("assets/minecraft/textures/")));
        let model: Value = serde_json::from_slice(&plants.models[0].1).unwrap();
        assert_eq!(model["textures"], value!({ "a": "flint:block/plant/poppy", "b": "block/stone" }));

        let (mut tiles, mut files) = (Tiles::default(), Vec::new());
        plants.bedrock_files(|path| path == "textures/blocks/flower_rose.png", &mut tiles, &mut files);
        assert!(!tiles.named.contains_key("poppy"), "a plugin repaints it");
        assert_eq!(tiles.named["wheat"]["textures"].as_array().unwrap().len(), 8);
        assert_eq!(tiles.named["firefly_bush"]["textures"], value!(["textures/blocks/flint/plant/firefly_bush", "textures/blocks/firefly_bush_firefly"]));
        assert_eq!(tiles.moving.len(), PLANTS.len() - 1);
        for b in &tiles.moving {
            let path = b["flipbook_texture"].as_str().unwrap();
            assert_eq!(tiles.named[b["atlas_tile"].as_str().unwrap()]["textures"][b["atlas_index"].as_u64().unwrap() as usize], path);
            assert!(["png", "texture_set.json"].iter().all(|end| files.iter().any(|(name, _)| *name == format!("{path}.{end}"))));
        }
        assert!(from(SAID, &|_| Err("no line".into()), &|| Ok(Vec::new())).err().is_some_and(|e| e == "no line"));
    }

    #[test]
    fn what_packs_make_of_them_bends_too() {
        let model = |picture: &str| format!(r#"{{ "textures": {{ "a": "{picture}", "b": "block/stone" }}, "elements": [] }}"#).into_bytes();
        let mut files: BTreeMap<String, Vec<u8>> = [
            ("assets/x/models/block/three_poppies.json", model("minecraft:block/poppy")),
            ("assets/x/models/block/ferns.json", model("block/fern")),
            ("assets/x/models/item/poppy.json", model("block/poppy")),
            ("assets/minecraft/models/block/potted_poppy.json", model("block/poppy")),
            ("assets/minecraft/textures/block/fern.png", picture()),
        ]
        .map(|(path, bytes)| (path.to_string(), bytes))
        .into();
        let before = files.clone();
        let lent = made().in_packs(&mut files);
        assert_eq!(lent, ["assets/flint/textures/block/plant/poppy.png", "assets/flint/textures/block/plant/poppy.png.mcmeta"]);
        for path in &lent {
            assert!(files.remove(path).is_some());
        }
        let changed: Vec<&String> = files.iter().filter(|(path, bytes)| before[*path] != **bytes).map(|(path, _)| path).collect();
        assert_eq!(changed, ["assets/x/models/block/three_poppies.json"], "no item, no pot, and not what a pack repaints");
        let model: Value = serde_json::from_slice(&files[changed[0]]).unwrap();
        assert_eq!(model["textures"], value!({ "a": "flint:block/plant/poppy", "b": "block/stone" }));
    }

    #[test]
    fn every_plant_is_one_picture_on_both_editions() {
        for (name, tile, _) in PLANTS {
            assert!(crate::plugin::repaint::on_bedrock(&format!("block/{name}")).is_some(), "{name} ({tile})");
        }
        let once: BTreeSet<&str> = PLANTS.iter().map(|p| p.0).collect();
        assert_eq!(once.len(), PLANTS.len());
    }

    #[test]
    fn plants_of_plugins_bend_too() {
        let plant = Some(crate::plugin::PlantSpec { grows_on: Vec::new(), replaceable: false, tall: false, bone_meal: None });
        let tall = plant.clone().map(|p| crate::plugin::PlantSpec { tall: true, ..p });
        let own = Some(moves(SAID, vec![0]));
        let mut blocks: Vec<(String, CustomBlock)> = [
            block("rock", "Rock"),
            CustomBlock { plant: plant.clone(), texture: picture(), ..block("rice", "Rice") },
            CustomBlock { plant: tall, texture: picture(), top: Some(picture()), ..block("corn", "Corn") },
            CustomBlock { plant, moves: own.clone(), ..block("lamp_flower", "Lamp Flower") },
        ]
        .into_iter()
        .map(|b| (format!("a:{}", b.name), b))
        .collect();
        plugins(&mut blocks, SAID);
        let moves = |i: usize| (blocks[i].1.moves.is_some(), moving::of(&blocks[i].1.texture).is_some());
        assert_eq!([moves(0), moves(1), moves(2), moves(3)], [(false, false), (true, true), (true, true), (true, false)]);
        assert!(moving::of(blocks[2].1.top.as_ref().unwrap()).is_some());
        assert_eq!(*moving::still(&blocks[1].1.texture), *picture());
    }
}
