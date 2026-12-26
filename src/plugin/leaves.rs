//! The game's own leaves shake in the wind (`content.leaves-in-wind` in the plugin API), on the block
//! itself, for players of both editions with nothing installed.
//!
//! Neither client can bend a block that a server tells it of, but both draw pictures that move. So the
//! packs give each kind of leaves such a picture in place of the still one: the leaves in it are
//! pushed to and fro by a few waves that run across, and as the picture goes on over the edge, so do
//! the waves. Every pixel keeps the colour it has, and nothing is mixed: at rest it is the game's own
//! picture, drawn four times as fine so that leaves can move by less than a pixel.
//!
//! A pack says once how fast a picture moves. For a storm there is a second set of blocks with
//! wilder pictures (`data::leaves`), which a player is shown in place of the leaves of some chunks
//! (`show-storm-leaves`).
//!
//! No picture of Mojang's is part of Flint or of a plugin: they are read from the game's files at
//! Mojang (`vanilla::client`, `vanilla::bedrock`) when the packs are made. Without them all leaves
//! stay as they are.

use super::content::json;
use super::{BlockDrops, BlockLook, BlockMaterial, BlockShape, BlockTurn, CustomBlock, LeafSway, LeavesInWind, ToolLevel};
use crate::data::leaves::{KINDS, STORM};
use crate::skin::image::Image;
use parking_lot::Mutex;
use serde_json::json as value;
use std::f32::consts::TAU;
use std::sync::Arc;

/// How many pixels a pixel of the game's picture becomes, along each side.
const FINER: usize = 4;
/// How wide the game's pictures are.
const SIDE: usize = 16;

/// A wave across the picture: how often it is there from left to right and from top to bottom, how
/// often it comes by in one round, by how many pixels it pushes sideways and up, and where it begins.
struct Wave(f32, f32, f32, f32, f32, f32);

struct Wind {
    /// In one round.
    frames: usize,
    waves: &'static [Wave],
    /// How far all leaves together lean to and fro, in pixels.
    lean: f32,
    /// How much stronger and weaker it gets in a round: once, and a second time in gusts.
    gusts: [f32; 2],
    force: f32,
}

const CALM: Wind = Wind {
    frames: 40,
    waves: &[Wave(1.0, 0.0, 1.0, 0.45, 0.18, 0.0), Wave(1.0, 1.0, 2.0, 0.25, 0.18, 1.9), Wave(0.0, 1.0, 1.0, 0.22, 0.12, 4.1)],
    lean: 0.35,
    gusts: [0.3, 0.0],
    force: 1.0,
};

const STORMY: Wind = Wind {
    frames: 48,
    waves: &[
        Wave(1.0, 0.0, 2.0, 0.55, 0.22, 0.0),
        Wave(1.0, 1.0, 4.0, 0.30, 0.22, 1.9),
        Wave(0.0, 1.0, 3.0, 0.26, 0.18, 4.1),
        Wave(0.0, 0.0, 6.0, 0.35, 0.30, 2.2),
        Wave(0.0, 0.0, 4.0, 0.55, 0.25, 0.7),
    ],
    lean: 1.1,
    gusts: [0.3, 0.25],
    force: 1.1,
};

impl Wind {
    /// Which pixel of the game's picture each pixel of all frames shows, one frame under the other.
    fn sources(&self, reach: f32) -> Vec<u8> {
        let fine = SIDE * FINER;
        let mut out = Vec::with_capacity(self.frames * fine * fine);
        for frame in 0..self.frames {
            let t = frame as f32 / self.frames as f32;
            let gust = self.force * reach * (0.7 + self.gusts[0] * (TAU * t).sin() + self.gusts[1] * (TAU * 2.0 * t + 1.0).sin());
            let lean = self.lean * (TAU * t - 0.6).sin();
            for i in 0..fine * fine {
                let (u, v) = (((i % fine) as f32 + 0.5) / FINER as f32, ((i / fine) as f32 + 0.5) / FINER as f32);
                let (mut dx, mut dy) = (lean, 0.0);
                for Wave(across, down, times, push, lift, from) in self.waves {
                    let at = TAU * (across * u / SIDE as f32 + down * v / SIDE as f32 - times * t) + from;
                    dx += push * at.sin();
                    dy += lift * at.cos();
                }
                let within = |v: f32| (v.floor() as i32).rem_euclid(SIDE as i32) as u8;
                out.push(within(u + dx * gust) + within(v + dy * gust) * SIDE as u8);
            }
        }
        out
    }

    /// For how many ticks each frame is seen when a round takes this long.
    fn ticks(&self, seconds: f32) -> u32 {
        (seconds * 20.0 / self.frames as f32).round().max(1.0) as u32
    }
}

/// The frames of a picture, one under the other.
fn moving(picture: &Image, sources: &[u8]) -> Vec<u8> {
    let fine = (SIDE * FINER) as u32;
    let rgba = sources.iter().flat_map(|&at| picture.get(at as u32 % SIDE as u32, at as u32 / SIDE as u32)).collect();
    Image { w: fine, h: sources.len() as u32 / fine, rgba }.encode_png()
}

/// A picture that moves, for both editions.
struct Moving {
    picture: Vec<u8>,
    /// The one without holes, which Bedrock draws leaves with that are far away, or everywhere
    /// on weak devices. None: Mojang's could not be had, and those stay still.
    whole: Option<Vec<u8>>,
}

struct Kind {
    /// Which of `KINDS`.
    of: usize,
    /// The game's picture.
    still: Vec<u8>,
    calm: Moving,
    storm: Moving,
}

/// All leaves that move.
pub struct Leaves {
    kinds: Vec<Kind>,
    /// For how many ticks each frame is seen.
    ticks: [u32; 2],
    said: [f32; 4],
}

/// What is wrong with what a plugin says of them.
fn problem(said: &LeavesInWind) -> Option<&'static str> {
    let fine = |s: &LeafSway| (0.0..=4.0).contains(&s.reach) && (0.5..=60.0).contains(&s.seconds);
    (!fine(&said.calm) || !fine(&said.storm)).then_some("`reach` must be from 0 to 4 and `seconds` from 0.5 to 60")
}

fn numbers(said: &LeavesInWind) -> [f32; 4] {
    [said.calm.reach, said.calm.seconds, said.storm.reach, said.storm.seconds]
}

/// Make the pictures, from Mojang's. None (with a word in the log) when those cannot be had.
pub fn make(plugin: &str, said: LeavesInWind) -> Option<Arc<Leaves>> {
    if let Some(why) = problem(&said) {
        log::error!("plugin {plugin}: leaves do not move in the wind: {why}");
        return None;
    }
    // (The packs are made again whenever a plugin is loaded again.)
    static LAST: Mutex<Option<Arc<Leaves>>> = Mutex::new(None);
    let mut last = LAST.lock();
    if let Some(same) = last.as_ref().filter(|l| l.said == numbers(&said)) {
        return Some(same.clone());
    }
    let whole = |file: &str| crate::vanilla::bedrock::picture(&format!("resource_pack/textures/blocks/{file}_opaque.png"));
    match from(said, &crate::vanilla::client::texture, &whole) {
        Ok(made) => {
            *last = Some(Arc::new(made));
            last.clone()
        }
        Err(e) => {
            log::warn!("plugin {plugin}: leaves do not move in the wind, as the game's pictures of them are not at hand: {e}");
            None
        }
    }
}

type Source<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;

/// The same with Java's pictures from `texture` and Bedrock's from `whole`, by their names.
fn from(said: LeavesInWind, texture: Source, whole: Source) -> Result<Leaves, String> {
    let read = |png: &[u8]| match Image::decode_png(png) {
        Ok(i) if (i.w, i.h) == (SIDE as u32, SIDE as u32) => Ok(i),
        Ok(i) => Err(format!("one is {}x{}", i.w, i.h)),
        Err(e) => Err(e),
    };
    let (calm, storm) = (CALM.sources(said.calm.reach), STORMY.sources(said.storm.reach));
    let mut kinds = Vec::with_capacity(KINDS.len());
    for (of, k) in KINDS.iter().enumerate() {
        let still = texture(&format!("block/{}", k.name))?;
        let picture = read(&still)?;
        let far = whole(k.picture).and_then(|png| read(&png)).inspect_err(|e| log::debug!("leaves far away stay still on Bedrock: {}: {e}", k.picture)).ok();
        let both = |sources: &[u8]| Moving { picture: moving(&picture, sources), whole: far.as_ref().map(|f| moving(f, sources)) };
        kinds.push(Kind { of, calm: both(&calm), storm: both(&storm), still });
    }
    Ok(Leaves { kinds, ticks: [CALM.ticks(said.calm.seconds), STORMY.ticks(said.storm.seconds)], said: numbers(&said) })
}

/// How Bedrock draws leaves: with holes near by and without them far away.
pub const RENDER: &str = "alpha_test_to_opaque";
/// How metallic, bright, rough and clear to the light they are in Vibrant Visuals: what Mojang's
/// own maps for them have on average, as those do not move along.
const SHINE: [u8; 4] = [0, 0, 200, 110];

impl Leaves {
    /// The blocks that stand in for them in a storm.
    pub fn blocks(&self) -> impl Iterator<Item = (String, CustomBlock)> {
        self.kinds.iter().map(|k| {
            let name = format!("{STORM}{}", KINDS[k.of].name);
            (format!("flint:{name}"), stand_in(name, k.still.clone()))
        })
    }

    pub fn java_files(&self, zip: &mut super::zip::Zip) {
        for k in &self.kinds {
            let name = KINDS[k.of].name;
            let at = [format!("minecraft/textures/block/{name}"), format!("flint/textures/block/{STORM}{name}")];
            for ((at, moving), ticks) in at.iter().zip([&k.calm, &k.storm]).zip(self.ticks) {
                zip.file(&format!("assets/{at}.png"), &moving.picture);
                zip.file(&format!("assets/{at}.png.mcmeta"), &json(value!({ "animation": { "frametime": ticks } })));
            }
        }
    }

    /// `tile`: what the atlas calls the picture of the block with this id.
    pub fn bedrock_files(&self, tile: impl Fn(&str) -> Option<String>, terrain: &mut serde_json::Map<String, serde_json::Value>, files: &mut Vec<(String, Vec<u8>)>) {
        let mut books = Vec::new();
        for k in &self.kinds {
            let kind = &KINDS[k.of];
            let of_storm = tile(&format!("flint:{STORM}{}", kind.name));
            let both = [(Some(kind.tile.to_string()), "", &k.calm), (of_storm, STORM, &k.storm)];
            for ((tile, before, moving), ticks) in both.into_iter().zip(self.ticks) {
                let Some(tile) = tile else { continue };
                let near = format!("textures/blocks/flint/{before}{}", kind.name);
                let far = match moving.whole {
                    Some(_) => format!("{near}_opaque"),
                    None => format!("textures/blocks/{}_opaque", kind.picture),
                };
                terrain.insert(tile.clone(), value!({ "textures": [&near, &far] }));
                for (i, (path, png)) in [(near, Some(&moving.picture)), (far, moving.whole.as_ref())].into_iter().enumerate() {
                    let Some(png) = png else { continue };
                    books.push(value!({ "flipbook_texture": path, "atlas_tile": tile, "atlas_index": i, "ticks_per_frame": ticks, "blend_frames": false }));
                    let file = path.rsplit('/').next().unwrap_or(&path);
                    let shine = value!({ "format_version": "1.21.30", "minecraft:texture_set": { "color": file, "metalness_emissive_roughness_subsurface": SHINE } });
                    files.push((format!("{path}.png"), png.clone()));
                    files.push((format!("{path}.texture_set.json"), json(shine)));
                }
            }
        }
        files.push(("textures/flipbook_textures.json".into(), json(books.into())));
    }
}

/// A block that is like leaves to dig and to look at. It drops nothing: it is never really there.
fn stand_in(name: String, still: Vec<u8>) -> CustomBlock {
    CustomBlock {
        display_name: "Leaves".into(),
        name,
        moves: None,
        texture: still,
        top: None,
        bottom: None,
        front: None,
        back: None,
        left: None,
        right: None,
        material: BlockMaterial::Leaves,
        hardness: 0.2,
        blast_resistance: 0.2,
        light: 0,
        needs: ToolLevel::Hand,
        drops: BlockDrops::Nothing,
        turns: BlockTurn::Fixed,
        emits_redstone: false,
        fireproof: false,
        look: BlockLook::SeeThrough,
        model: None,
        shape: BlockShape::Cube,
        holds: None,
        keeps_data: false,
        plant: None,
        growth: None,
        properties: Vec::new(),
        waterlogs: true,
        item_texture: None,
        redstone_only: false,
        sapling: None,
        decays: false,
        item_traits: None,
        fluid: None,
        climbable: false,
        sounds: None,
        places: Vec::new(),
        seats: Vec::new(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A picture whose pixels are all different, one of them clear.
    fn picture() -> Image {
        let mut i = Image::new(16, 16);
        (0..256).for_each(|p| i.set(p % 16, p / 16, [p as u8, 200, 3, if p == 7 { 0 } else { 255 }]));
        i
    }

    const SAID: LeavesInWind = LeavesInWind { calm: LeafSway { reach: 1.0, seconds: 4.0 }, storm: LeafSway { reach: 1.0, seconds: 2.4 } };

    pub fn made(whole: bool) -> Leaves {
        let png = picture().encode_png();
        let far = |file: &str| if whole && file != "leaves_oak" { Ok(png.clone()) } else { Err("none".into()) };
        from(SAID, &|_| Ok(png.clone()), &far).unwrap()
    }

    /// How far a frame is from the one before it, or from the still picture, in pixels at most.
    fn far(a: &[u8], b: &[u8]) -> i32 {
        let apart = |a: i32, b: i32| (a - b).rem_euclid(16).min((b - a).rem_euclid(16));
        a.iter().zip(b).map(|(&a, &b)| apart(a as i32 % 16, b as i32 % 16).max(apart(a as i32 / 16, b as i32 / 16))).max().unwrap()
    }

    #[test]
    fn leaves_move_a_little_and_more_in_a_storm() {
        let still = CALM.sources(0.0);
        assert!(still.iter().enumerate().all(|(i, &at)| at as usize == i % 64 / 4 + i / 64 % 64 / 4 * 16), "the game's own picture");
        for (wind, most) in [(&CALM, 2), (&STORMY, 3)] {
            let all = wind.sources(1.0);
            let frames: Vec<&[u8]> = all.chunks(64 * 64).collect();
            assert_eq!(frames.len(), wind.frames);
            let widest = frames.iter().map(|f| far(f, &still[..64 * 64])).max().unwrap();
            assert_eq!(widest, most);
            // From the last one it goes on with the first.
            let steps: Vec<i32> = (0..frames.len()).map(|i| far(frames[i], frames[(i + 1) % frames.len()])).collect();
            assert!(steps.iter().all(|&s| s <= most - 1), "{steps:?}");
            assert!(frames.iter().zip(&frames[1..]).filter(|(a, b)| a != b).count() > wind.frames * 9 / 10);
        }
        assert_eq!([CALM.ticks(4.0), CALM.ticks(0.5), STORMY.ticks(2.4), STORMY.ticks(7.2)], [2, 1, 1, 3]);
        // No colour comes to be that was not there.
        let moved = moving(&picture(), &CALM.sources(1.0)[..64 * 64]);
        let moved = Image::decode_png(&moved).unwrap();
        assert!((moved.w, moved.h) == (64, 64) && moved.rgba.chunks(4).all(|p| p[1..3] == [200, 3] && (p[3] == 0) == (p[0] == 7)));
    }

    #[test]
    fn both_packs_get_them() {
        let leaves = made(true);
        let mut zip = crate::plugin::zip::Zip::new();
        leaves.java_files(&mut zip);
        let names = zip.files();
        assert_eq!(names.iter().filter(|n| n.ends_with(".mcmeta")).count(), 28);
        assert!(["minecraft/textures/block/cherry_leaves.png", "flint/textures/block/storm_in_cherry_leaves.png"].iter().all(|n| names.contains(&format!("assets/{n}"))));

        let (mut terrain, mut files) = (serde_json::Map::new(), Vec::new());
        leaves.bedrock_files(|id| Some(id.replace(':', "_")), &mut terrain, &mut files);
        assert_eq!(terrain["big_oak_leaves"]["textures"], value!(["textures/blocks/flint/dark_oak_leaves", "textures/blocks/flint/dark_oak_leaves_opaque"]));
        assert_eq!(terrain["flint_storm_in_birch_leaves"]["textures"][0], "textures/blocks/flint/storm_in_birch_leaves");
        // Where Mojang's could not be had, those far away are the game's own.
        assert_eq!(terrain["oak_leaves"]["textures"], value!(["textures/blocks/flint/oak_leaves", "textures/blocks/leaves_oak_opaque"]));
        let file = |name: &str| files.iter().find(|(n, _)| n == name).map(|(_, data)| data);
        let books: serde_json::Value = serde_json::from_slice(file("textures/flipbook_textures.json").unwrap()).unwrap();
        let books = books.as_array().unwrap();
        assert_eq!(books.len(), 14 * 4 - 2);
        for b in books {
            let path = b["flipbook_texture"].as_str().unwrap();
            assert!(file(&format!("{path}.png")).is_some() && file(&format!("{path}.texture_set.json")).is_some());
            assert_eq!(terrain[b["atlas_tile"].as_str().unwrap()]["textures"][b["atlas_index"].as_u64().unwrap() as usize], path);
            assert_eq!(b["ticks_per_frame"], if path.contains("storm") { 1 } else { 2 });
        }
    }

    #[test]
    fn without_the_games_pictures_there_are_none() {
        let none = |_: &str| Err::<Vec<u8>, String>("no line".into());
        assert_eq!(from(SAID, &none, &none).err().unwrap(), "no line");
        let small = |_: &str| Ok(Image::new(8, 8).encode_png());
        assert!(from(SAID, &small, &none).err().unwrap().contains("8x8"));
        assert!(problem(&SAID).is_none());
        assert!(problem(&LeavesInWind { calm: LeafSway { reach: f32::NAN, seconds: 4.0 }, ..SAID }).is_some());
        assert!(problem(&LeavesInWind { storm: LeafSway { reach: 1.0, seconds: 0.1 }, ..SAID }).is_some());
    }
}
