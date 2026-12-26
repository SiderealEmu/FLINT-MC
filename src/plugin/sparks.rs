//! Particles of a plugin's own (`gems:spark`): small pictures that fly for a moment, shown by
//! `spawn-particle` and `/particle` as the game's own are.
//!
//! Bedrock's packs can hold new particles, so a burst of them is one short packet there
//! ([`Burst::for_bedrock`]). Java's cannot: a pack may only draw the game's particles in another
//! way. There each one is a text display with a single character, a picture of a font of
//! its own ([`FONT`]), which only that client is told of and which lives as long as the particle
//! (`java::conn::sparks`).
//!
//! One that comes from a file ([`super::particle_files`]) says by itself what appears when: Bedrock's pack has that file, and
//! Java's font the parts of its picture.

use super::CustomParticle;
use super::content::{JavaFiles, json, name_problem, split};
use super::particle_files::Effect;
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use serde_json::json as j;
use std::sync::Arc;

/// The largest picture, and how many may follow one another.
const MAX_SIDE: u32 = 64;
const MAX_FRAMES: u32 = 32;
const MAX_TEXTURE_BYTES: usize = 512 << 10;
/// The largest picture that a file cuts its own out of, and the longest file.
const MAX_SHEET: u32 = 512;
const MAX_FILE: usize = 256 << 10;
/// How many variables whoever starts one may give it.
const MAX_VARIABLES: usize = 32;
/// How many particles all plugins may have together, and pictures of them.
const MAX_KINDS: usize = 512;
const MAX_PICTURES: u32 = 4096;
/// How large one is at most, in blocks, and how long it lives, in ticks.
const MAX_SIZE: f32 = 8.0;
const MAX_LIFE: u32 = 200;
const MAX_SPIN: f32 = 45.0;

/// How many of them a player is shown of one burst.
pub const MOST: i32 = 64;

/// The font that has their pictures on Java.
pub const FONT: &str = "flint:particles";
/// A character of it with no picture that is one pixel wide: with it at its side a picture stands
/// in the middle of a text display. The pictures' characters follow it.
const BESIDE: char = '\u{e000}';
/// How large a character of it is in the world, in blocks: 8 pixels of a text display.
pub const GLYPH: f32 = 0.2;

/// One plugin particle.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    /// `gems:spark`.
    pub id: String,
    png: Vec<u8>,
    /// How wide each of its pictures is, and how many there are.
    side: u32,
    pub frames: u32,
    /// Which of the font's pictures is its first.
    first: u32,
    /// Its size as it appears and at the end, in blocks.
    pub size: [f32; 2],
    /// The shortest and the longest life, in ticks.
    pub life: [u32; 2],
    pub gravity: f32,
    pub drag: f32,
    pub spin: f32,
    pub glows: bool,
    pub fades: bool,
    /// What colour it is all in all, for players without the pack.
    pub colour: [f32; 3],
    /// What its file says, if it has one.
    pub effect: Option<Arc<Effect>>,
    /// The file and the picture that goes with it, for Bedrock's pack.
    file: Option<[Vec<u8>; 2]>,
}

impl Kind {
    /// Once its picture is in the packs.
    pub fn packed(&mut self) {
        self.png = Vec::new();
        self.file = None;
    }
}

/// Some of them that appear together, as players are told.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Burst {
    pub id: String,
    /// What its colours are multiplied with, and its size.
    pub tint: [f32; 3],
    pub scale: f32,
    /// Shown whatever the client's settings and line are.
    pub force: bool,
    pub pos: [f64; 3],
    /// As for the game's own: how far they are spread out; with a `count` of 0 there is one, and
    /// this times the speed is the way it flies.
    pub spread: [f32; 3],
    pub speed: f32,
    pub count: i32,
    /// The variables that its file is told, if it has one: the rest is up to the file then.
    #[serde(default)]
    pub given: Option<Vec<(String, f32)>>,
}

/// What follows a particle's name.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub tint: [f32; 3],
    pub scale: f32,
    /// What its file is told, if it has one.
    pub given: Option<Vec<(String, f32)>>,
}

/// Reads `{color:[1.0,0.5,0.0],scale:2.0}`, and for one with a file `{variables:{"speed":2.0}}` too.
pub fn options(opts: Option<&Compound>, from_file: bool) -> Result<Options, String> {
    let (mut tint, mut scale) = ([1.0; 3], 1.0);
    let mut given = Vec::new();
    for (key, value) in opts.into_iter().flat_map(|o| &*o.0) {
        match (key.as_str(), value) {
            ("variables", Tag::Compound(all)) if from_file => {
                for (name, v) in &*all.0 {
                    let v = v.as_f64().ok_or_else(|| format!("its variable {name} is not a number"))? as f32;
                    let name = name.to_ascii_lowercase();
                    let own = ["variable.", "v."].iter().find_map(|f| name.strip_prefix(f)).unwrap_or(&name);
                    if own.is_empty() || own.len() > 64 || !own.bytes().all(|c| c.is_ascii_alphanumeric() || b"._".contains(&c)) {
                        return Err(format!("{name:?} is no variable's name"));
                    }
                    given.push((own.to_string(), v));
                }
            }
            ("color", v) => {
                let rgb = crate::game::particle::color(v, false)?;
                tint = [16, 8, 0].map(|by| (rgb >> by & 0xff) as f32 / 255.0);
                given.extend(["color.r", "color.g", "color.b"].iter().zip(tint).map(|(name, v)| (name.to_string(), v)));
            }
            ("scale", v) => {
                let v = v.as_f64().ok_or("its scale is not a number")? as f32;
                if !(0.01..=100.0).contains(&v) {
                    return Err(format!("its scale is {v}: it must be from 0.01 to 100"));
                }
                scale = v;
                given.push(("scale".into(), v));
            }
            (other, _) => {
                let there = if from_file { "color, scale and variables" } else { "color and scale" };
                return Err(format!("this particle has no option \"{other}\", only {there}"));
            }
        }
    }
    if given.len() > MAX_VARIABLES {
        return Err(format!("{} variables are more than the {MAX_VARIABLES} there can be", given.len()));
    }
    Ok(Options { tint, scale, given: from_file.then_some(given) })
}

/// Particles that appear, if a plugin has some of that name.
pub fn burst(id: &str, opts: Option<&Compound>, force: bool, pos: [f64; 3], spread: [f32; 3], speed: f32, count: i32) -> Option<Result<Burst, String>> {
    let from_file = super::content::get()?.particle(id)?.effect.is_some();
    Some(options(opts, from_file).map(|Options { tint, scale, given }| Burst { id: id.to_string(), tint, scale, force, pos, spread, speed, count, given }))
}

/// The same, or its picture for Java and what its file says.
fn read_whole(p: &CustomParticle) -> Result<(Image, Option<Arc<Effect>>), String> {
    let Some(file) = &p.file else { return read(p).map(|picture| (picture, None)) };
    named_well(p)?;
    if file.len() > MAX_FILE {
        return Err(format!("its file is larger than {} KiB", MAX_FILE >> 10));
    }
    let sheet = match super::content::png_size(&p.texture) {
        None => return Err("its picture is not a PNG file".into()),
        Some((w, h)) if !(1..=MAX_SHEET).contains(&w) || !(1..=MAX_SHEET).contains(&h) => {
            return Err(format!("its picture is {w}x{h}: with a file it may have up to {MAX_SHEET} pixels each way"));
        }
        Some(_) => Image::decode_png(&p.texture).map_err(|e| format!("its picture cannot be read: {e}"))?,
    };
    let effect = Effect::read(file)?;
    Ok((effect.column(&sheet), Some(Arc::new(effect))))
}

fn named_well(p: &CustomParticle) -> Result<(), String> {
    if let Some(why) = name_problem(&p.name) {
        return Err(why);
    }
    if p.texture.len() > MAX_TEXTURE_BYTES {
        return Err(format!("its picture is larger than {} KiB", MAX_TEXTURE_BYTES >> 10));
    }
    Ok(())
}

/// What is wrong with a particle a plugin declared, or its picture.
fn read(p: &CustomParticle) -> Result<Image, String> {
    named_well(p)?;
    let picture = match super::content::png_size(&p.texture) {
        None => return Err("its picture is not a PNG file".into()),
        Some((w, h)) if w == 0 || w > MAX_SIDE || h == 0 || h % w != 0 || h / w > MAX_FRAMES => {
            return Err(format!(
                "its picture is {w}x{h}: it must be at most {MAX_SIDE} wide and as high as it is wide, or up to {MAX_FRAMES} times as high to hold several"
            ));
        }
        Some(_) => Image::decode_png(&p.texture).map_err(|e| format!("its picture cannot be read: {e}"))?,
    };
    let within = |what: &str, v: f32, least: f32, most: f32| {
        let fits = (least..=most).contains(&v);
        if fits { Ok(()) } else { Err(format!("its {what} is {v}: it must be from {least} to {most}")) }
    };
    within("size", p.size, 0.01, MAX_SIZE)?;
    within("size at the end", p.end_size.unwrap_or(p.size), 0.0, MAX_SIZE)?;
    within("gravity", p.gravity, -1.0, 1.0)?;
    within("drag", p.drag, 0.0, 1.0)?;
    within("spin", p.spin, -MAX_SPIN, MAX_SPIN)?;
    if !(1..=MAX_LIFE).contains(&p.max_life) || p.min_life == 0 {
        return Err(format!("it lives {} to {} ticks: it must be from 1 to {MAX_LIFE}", p.min_life, p.max_life));
    }
    Ok(picture)
}

/// The colour of a picture all in all: what one sees of it from far away.
fn mean(picture: &Image) -> [f32; 3] {
    let (sum, all) = picture.rgba.chunks_exact(4).fold(([0u64; 3], 0u64), |(sum, all), px| {
        let a = px[3] as u64;
        ([0, 1, 2].map(|i| sum[i] + px[i] as u64 * a), all + a)
    });
    sum.map(|v| if all == 0 { 1.0 } else { v as f32 / all as f32 / 255.0 })
}

/// The particles with nothing wrong, by id. What there is no room for goes into `left_out`.
pub fn check(declared: Vec<(String, CustomParticle)>, left_out: &mut Vec<String>) -> Vec<Arc<Kind>> {
    let mut good: Vec<Arc<Kind>> = Vec::new();
    let mut pictures = 0;
    for (plugin, p) in declared {
        let id = format!("{plugin}:{}", p.name);
        let (picture, effect) = match read_whole(&p) {
            Ok(all) => all,
            Err(why) => {
                log::error!("plugin {plugin}: particle \"{}\" is left out: {why}", p.name);
                continue;
            }
        };
        let frames = picture.h / picture.w;
        if good.iter().any(|o| o.id == id) {
            log::error!("plugin {plugin}: particle \"{}\" is declared twice; the first one counts", p.name);
        } else if good.len() >= MAX_KINDS || pictures + frames > MAX_PICTURES {
            left_out.push(format!(
                "the particle {id} is left out: the server holds at most {MAX_KINDS} plugin particles with {MAX_PICTURES} pictures, all plugins together"
            ));
        } else if let Some(effect) = effect {
            let (size, _) = effect.about();
            good.push(Arc::new(Kind {
                id,
                side: picture.w,
                frames,
                first: pictures,
                size: [size; 2],
                life: [1; 2],
                gravity: 0.0,
                drag: 0.0,
                spin: 0.0,
                glows: !effect.lit,
                fades: false,
                colour: mean(&picture),
                png: picture.encode_png(),
                effect: Some(effect),
                file: p.file.map(|file| [file, p.texture]),
            }));
            pictures += frames;
        } else {
            good.push(Arc::new(Kind {
                id,
                side: picture.w,
                frames,
                first: pictures,
                size: [p.size, p.end_size.unwrap_or(p.size)],
                life: [p.min_life.min(p.max_life), p.max_life],
                gravity: p.gravity,
                drag: p.drag,
                spin: p.spin.abs(),
                glows: p.glows,
                fades: p.fades,
                colour: mean(&picture),
                png: p.texture,
                effect: None,
                file: None,
            }));
            pictures += frames;
        }
    }
    good.sort_by(|a, b| a.id.cmp(&b.id));
    good
}

impl Kind {
    /// The character that shows one of its pictures on Java.
    fn glyph(&self, frame: u32) -> char {
        char::from_u32(BESIDE as u32 + 1 + self.first + frame).unwrap_or(BESIDE)
    }

    /// What a text display says to show one of its pictures.
    pub fn text(&self, frame: u32) -> String {
        [self.glyph(frame.min(self.frames - 1)), BESIDE].into_iter().collect()
    }

    /// Where its picture is in a pack.
    fn path(&self) -> String {
        let (ns, name) = split(&self.id);
        format!("{ns}/{name}")
    }
}

/// The pictures one below the other, as Java's font takes them: it finds out how wide a character
/// is from the last column with something in it, and they are all to be as wide as they are high.
/// So each has something in the last one, which is too faint to be drawn.
fn for_font(kind: &Kind) -> Vec<u8> {
    let Ok(mut picture) = Image::decode_png(&kind.png) else { return kind.png.clone() };
    let side = kind.side as usize;
    let mut changed = false;
    for frame in 0..kind.frames as usize {
        let last = |row: usize| ((frame * side + row) * side + side - 1) * 4 + 3;
        if (0..side).all(|row| picture.rgba[last(row)] == 0) {
            picture.rgba[last(0)] = 1;
            changed = true;
        }
    }
    if changed { picture.encode_png() } else { kind.png.clone() }
}

/// The particles' part of the Java pack.
pub fn java_files(kinds: &[Arc<Kind>], out: &mut impl JavaFiles) {
    if kinds.is_empty() {
        return;
    }
    let mut providers = vec![j!({ "type": "space", "advances": { BESIDE.to_string(): 1 } })];
    for k in kinds {
        let (ns, name) = split(&k.id);
        out.file(&format!("assets/{ns}/textures/font/particle/{name}.png"), &for_font(k));
        let chars: Vec<String> = (0..k.frames).map(|f| k.glyph(f).to_string()).collect();
        // (With this ascent its middle is where a text display stands.)
        providers.push(j!({ "type": "bitmap", "file": format!("{ns}:font/particle/{name}.png"), "ascent": 2, "height": 8, "chars": chars }));
    }
    let (ns, name) = split(FONT);
    out.file(&format!("assets/{ns}/font/{name}.json"), &json(j!({ "providers": providers })));
}

/// A number by chance with the spread of vanilla's (`nextGaussian`), in Bedrock's formulas.
const BELL: &str = "(math.random(-1.0,1.0)+math.random(-1.0,1.0)+math.random(-1.0,1.0))";
const TICKS: f32 = 20.0;

/// The particles' part of the Bedrock pack.
pub fn bedrock_files(kinds: &[Arc<Kind>], out: &mut Vec<(String, Vec<u8>)>) {
    for k in kinds {
        let path = k.path();
        if let Some([file, png]) = &k.file {
            // As it came, but for its name and where its picture is.
            let mut all = super::particle_files::json(file).unwrap_or_default();
            let about = &mut all["particle_effect"]["description"];
            about["identifier"] = j!(k.id);
            about["basic_render_parameters"]["texture"] = j!(format!("textures/particle/{path}"));
            if about["basic_render_parameters"]["material"].is_null() {
                about["basic_render_parameters"]["material"] = j!("particles_alpha");
            }
            out.push((format!("particles/{path}.particle.json"), json(all)));
            out.push((format!("textures/particle/{path}.png"), png.clone()));
            continue;
        }
        let age = "variable.particle_age/variable.particle_lifetime";
        // (Half as wide as it is seen.)
        let [start, end] = k.size.map(|v| v / 2.0);
        let size = match start == end {
            true => format!("variable.flint_s*{start:?}"),
            false => format!("variable.flint_s*({start:?}+({:?})*{age})", end - start),
        };
        let mut uv = j!({ "texture_width": k.side, "texture_height": k.side * k.frames, "uv": [0, 0], "uv_size": [k.side, k.side] });
        if k.frames > 1 {
            uv["flipbook"] = j!({
                "base_UV": [0, 0], "size_UV": [k.side, k.side], "step_UV": [0, k.side],
                "frames_per_second": 8, "max_frame": k.frames, "stretch_to_lifetime": true, "loop": false,
            });
        }
        let life = k.life.map(|t| t as f32 / TICKS);
        let alpha = if k.fades { j!(format!("1.0-{age}")) } else { j!(1.0) };
        let along = |of: &dyn Fn(char) -> String| j!(['x', 'y', 'z'].map(of));
        let mut parts = j!({
            "minecraft:emitter_lifetime_once": {},
            "minecraft:emitter_rate_instant": { "num_particles": "variable.flint_n" },
            "minecraft:emitter_shape_point": { "offset": along(&|a| format!("{BELL}*variable.flint_{a}")) },
            // (Each by itself: a speed along each axis, and one that is the same for all.)
            "minecraft:particle_initial_speed": along(&|a| format!("{BELL}*variable.flint_v+variable.flint_v{a}")),
            "minecraft:particle_motion_dynamic": {
                "linear_acceleration": [0.0, -k.gravity * TICKS * TICKS, 0.0],
                "linear_drag_coefficient": -(1.0 - k.drag.min(0.99)).ln() * TICKS,
            },
            "minecraft:particle_lifetime_expression": { "max_lifetime": if life[0] == life[1] { j!(life[0]) } else { j!(format!("math.random({:?},{:?})", life[0], life[1])) } },
            "minecraft:particle_appearance_billboard": { "size": [size, size], "facing_camera_mode": "rotate_xyz", "uv": uv },
            "minecraft:particle_appearance_tinting": { "color": ["variable.flint_r", "variable.flint_g", "variable.flint_b", alpha] },
        });
        if k.spin > 0.0 {
            let rate = k.spin * TICKS;
            parts["minecraft:particle_initial_spin"] =
                j!({ "rotation": "math.random(0.0,360.0)", "rotation_rate": format!("math.random(-1.0,1.0)<0.0?-{rate:?}:{rate:?}") });
        }
        if !k.glows {
            parts["minecraft:particle_appearance_lighting"] = j!({});
        }
        let effect = j!({
            "format_version": "1.10.0",
            "particle_effect": {
                "description": {
                    "identifier": k.id,
                    "basic_render_parameters": { "material": "particles_blend", "texture": format!("textures/particle/{path}") },
                },
                "components": parts,
            },
        });
        out.push((format!("particles/{path}.particle.json"), json(effect)));
        out.push((format!("textures/particle/{path}.png"), k.png.clone()));
    }
}

impl Burst {
    /// What its particle's formulas are told, as Mojang's own server writes such variables; so many
    /// of them appear.
    pub fn for_bedrock(&self, count: i32) -> String {
        let said = |name: String, v: f32| j!({ "name": format!("variable.{name}"), "value": { "type": "float", "value": v } });
        if let Some(given) = &self.given {
            let all: Vec<_> = given.iter().map(|(name, v)| said(name.clone(), *v)).collect();
            return format!("{}\n", serde_json::Value::from(all));
        }
        let [r, g, b] = self.tint;
        // (One that has a way to fly has no other by chance.)
        let (by_chance, speed, way) = match self.count {
            0 => ([0.0; 3], 0.0, self.spread.map(|v| v * self.speed * TICKS)),
            _ => (self.spread, self.speed * TICKS, [0.0; 3]),
        };
        let all = [
            ("n", count as f32),
            ("x", by_chance[0]),
            ("y", by_chance[1]),
            ("z", by_chance[2]),
            ("v", speed),
            ("vx", way[0]),
            ("vy", way[1]),
            ("vz", way[2]),
            ("r", r),
            ("g", g),
            ("b", b),
            ("s", self.scale),
        ];
        let said: Vec<_> = all.iter().map(|(name, v)| said(format!("flint_{name}"), *v)).collect();
        format!("{}\n", serde_json::Value::from(said))
    }

    /// The nearest thing in the game itself, for Java players without the pack: dust.
    pub fn as_dust(&self, kind: &Kind) -> Option<crate::game::particle::Particle> {
        let rgb = [0, 1, 2].map(|i| (kind.colour[i] * self.tint[i] * 255.0).round() as i32);
        let mut dust = Compound::new();
        dust.insert("color", Tag::Int(rgb[0] << 16 | rgb[1] << 8 | rgb[2]));
        // (Dust of the size 1 is about as wide as most particles.)
        dust.insert("scale", Tag::Float((kind.size[0] * self.scale / GLYPH).clamp(0.01, 4.0)));
        crate::game::particle::parse(crate::game::particle::by_name("minecraft:dust")?, Some(&dust)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::content::{Declared, Registry, check as check_all, tests::png};

    fn declared(name: &str, texture: Vec<u8>) -> CustomParticle {
        CustomParticle {
            name: name.into(),
            texture,
            size: 0.2,
            end_size: None,
            min_life: 10,
            max_life: 20,
            gravity: 0.0,
            drag: 0.0,
            spin: 0.0,
            glows: false,
            fades: false,
            file: None,
        }
    }

    /// Pictures one below the other, each with nothing in it but a square in the middle.
    fn strip(side: u32, frames: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut all = Image::new(side, side * frames);
        for i in 0..frames {
            for y in side / 4..side * 3 / 4 {
                for x in side / 4..side * 3 / 4 {
                    let at = (((i * side + y) * side + x) * 4) as usize;
                    all.rgba[at..at + 4].copy_from_slice(&rgba);
                }
            }
        }
        all.encode_png()
    }

    #[test]
    fn what_is_wrong_is_left_out() {
        let ok = || declared("spark", png(8, [255; 4]));
        let bad = [
            ("its name", CustomParticle { name: "A spark".into(), ..ok() }),
            ("not a PNG", CustomParticle { texture: b"GIF89a".to_vec(), ..ok() }),
            ("128x128", CustomParticle { texture: png(128, [255; 4]), ..ok() }),
            ("8x33", CustomParticle { texture: Image::new(8, 33).encode_png(), ..ok() }),
            ("size is 9", CustomParticle { size: 9.0, ..ok() }),
            ("size is NaN", CustomParticle { size: f32::NAN, ..ok() }),
            ("size at the end is -1", CustomParticle { end_size: Some(-1.0), ..ok() }),
            ("gravity is inf", CustomParticle { gravity: f32::INFINITY, ..ok() }),
            ("drag is 2", CustomParticle { drag: 2.0, ..ok() }),
            ("spin is 90", CustomParticle { spin: 90.0, ..ok() }),
            ("0 to 20 ticks", CustomParticle { min_life: 0, ..ok() }),
            ("10 to 201 ticks", CustomParticle { max_life: 201, ..ok() }),
        ];
        for (why, p) in &bad {
            let said = read(p).err().unwrap_or_default();
            assert!(said.contains(why), "{why}: {said}");
        }
        let all = bad.into_iter().map(|(_, p)| p).chain([ok(), ok(), CustomParticle { min_life: 40, ..declared("ash", strip(4, 3, [9, 9, 9, 255])) }]);
        let good = check(all.map(|p| ("gems".to_string(), p)).collect(), &mut Vec::new());
        let ids: Vec<_> = good.iter().map(|k| (k.id.as_str(), k.frames, k.life, k.first)).collect();
        assert_eq!(ids, [("gems:ash", 3, [20, 20], 1), ("gems:spark", 1, [10, 20], 0)]);
        // There is only so much room.
        let mut left_out = Vec::new();
        let many = (0..MAX_KINDS + 1).map(|i| ("gems".to_string(), declared(&format!("p{i}"), png(1, [255; 4])))).collect();
        assert_eq!(check(many, &mut left_out).len(), MAX_KINDS);
        assert!(left_out[0].starts_with("the particle gems:p512 is left out"), "{left_out:?}");
    }

    fn compound(s: &str) -> Compound {
        match crate::command::snbt::parse_str(s) {
            Ok(Tag::Compound(c)) => c,
            _ => panic!("{s} is no compound"),
        }
    }

    #[test]
    fn options_are_a_colour_and_a_size() {
        let parse = |s: &str| options(Some(&compound(s)), false).map(|o| (o.tint, o.scale));
        assert_eq!(options(None, false), Ok(Options { tint: [1.0; 3], scale: 1.0, given: None }));
        assert_eq!(parse("{color:16711680,scale:2}"), Ok(([1.0, 0.0, 0.0], 2.0)));
        assert_eq!(parse("{color:[0.0,1.0,0.2]}"), Ok(([0.0, 1.0, 0.2], 1.0)));
        assert!(parse("{variables:{a:1}}").unwrap_err().contains("no option"));
        let given = |s: &str| options(Some(&compound(s)), true).map(|o| o.given.unwrap());
        assert_eq!(options(None, true).unwrap().given, Some(vec![]));
        assert_eq!(given(r#"{variables:{"variable.Color.r":0.5f,a:1}}"#), Ok(vec![("color.r".into(), 0.5), ("a".into(), 1.0)]));
        assert_eq!(given("{scale:2}"), Ok(vec![("scale".into(), 2.0)]));
        assert!(
            given(r#"{variables:{"a b":1}}"#).unwrap_err().contains("no variable's name") && given("{variables:{a:x}}").unwrap_err().contains("not a number")
        );
        assert!(parse("{scale:0.0}").unwrap_err().contains("0.01"));
        assert!(parse("{scale:NaN}").is_err() && parse("{colour:1}").unwrap_err().contains("colour"));
    }

    #[test]
    fn both_packs_have_them() {
        let mut p =
            CustomParticle { gravity: 0.04, drag: 0.1, spin: 9.0, fades: true, end_size: Some(0.0), ..declared("ash", strip(8, 4, [200, 100, 0, 255])) };
        let reg = Registry::build(check_all(Declared { particles: vec![("gems".into(), p.clone())], ..Default::default() }), 900).unwrap();
        // Java: a font with a character for each picture, all of the same width.
        let files = |zip: &crate::memory::Cold| crate::plugin::zip::read(zip).into_iter().collect::<std::collections::BTreeMap<_, _>>();
        let java = files(&reg.java_pack().unwrap().zip);
        let font: serde_json::Value = serde_json::from_slice(&java["assets/flint/font/particles.json"]).unwrap();
        assert_eq!(font["providers"][0], j!({ "type": "space", "advances": { "\u{e000}": 1 } }));
        assert_eq!(
            font["providers"][1],
            j!({ "type": "bitmap", "file": "gems:font/particle/ash.png", "ascent": 2, "height": 8, "chars": ["\u{e001}", "\u{e002}", "\u{e003}", "\u{e004}"] })
        );
        let drawn = Image::decode_png(&java["assets/gems/textures/font/particle/ash.png"]).unwrap();
        for frame in 0..4 {
            assert!((0..8).any(|y| drawn.rgba[((frame * 8 + y) * 8 + 7) * 4 + 3] != 0), "picture {frame} is as wide as it is high");
        }
        let kind = reg.particle("gems:ash").unwrap();
        assert_eq!((kind.text(0).as_str(), kind.text(3).as_str(), kind.text(9).as_str()), ("\u{e001}\u{e000}", "\u{e004}\u{e000}", "\u{e004}\u{e000}"));
        assert!(kind.colour[0] > 0.78 && kind.colour[1] < 0.4 && kind.colour[2] == 0.0, "{:?}", kind.colour);
        // Bedrock: a particle as its packs have them.
        let bedrock = files(&reg.bedrock_pack().unwrap().zip);
        assert_eq!(bedrock["textures/particle/gems/ash.png"], p.texture);
        let effect: serde_json::Value = serde_json::from_slice(&bedrock["particles/gems/ash.particle.json"]).unwrap();
        assert_eq!(effect["particle_effect"]["description"]["identifier"], "gems:ash");
        let parts = &effect["particle_effect"]["components"];
        assert_eq!(
            parts["minecraft:particle_appearance_billboard"]["size"][0],
            "variable.flint_s*(0.1+(-0.1)*variable.particle_age/variable.particle_lifetime)"
        );
        assert_eq!(parts["minecraft:particle_appearance_billboard"]["uv"]["flipbook"]["max_frame"], 4);
        assert_eq!(parts["minecraft:particle_motion_dynamic"]["linear_acceleration"][1].as_f64().map(f64::round), Some(-16.0));
        assert_eq!(parts["minecraft:particle_initial_spin"]["rotation_rate"], "math.random(-1.0,1.0)<0.0?-180.0:180.0");
        assert!(parts["minecraft:particle_appearance_lighting"].is_object());
        // One that glows is told no light.
        (p.glows, p.spin) = (true, 0.0);
        let mut files = Vec::new();
        bedrock_files(&check(vec![("gems".into(), p)], &mut Vec::new()), &mut files);
        let effect: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
        let parts = &effect["particle_effect"]["components"];
        assert!(parts["minecraft:particle_appearance_lighting"].is_null() && parts["minecraft:particle_initial_spin"].is_null());
    }

    #[test]
    fn bedrock_is_told_a_burst_in_one_go() {
        let some = Burst {
            id: "gems:ash".into(),
            tint: [1.0, 0.5, 0.0],
            scale: 2.0,
            force: false,
            pos: [0.0; 3],
            spread: [0.5, 1.0, 0.0],
            speed: 0.1,
            count: 20,
            given: None,
        };
        let value = |said: &str, name: &str| {
            let all: Vec<serde_json::Value> = serde_json::from_str(said).unwrap();
            let one = all.iter().find(|v| v["name"] == format!("variable.flint_{name}")).unwrap();
            assert_eq!(one["value"]["type"], "float");
            one["value"]["value"].as_f64().unwrap() as f32
        };
        let said = some.for_bedrock(12);
        assert!(said.ends_with("]\n"));
        assert_eq!(["n", "x", "y", "z", "v", "vx", "r", "g", "s"].map(|n| value(&said, n)), [12.0, 0.5, 1.0, 0.0, 2.0, 0.0, 1.0, 0.5, 2.0]);
        // One with a way to fly.
        let one = Burst { count: 0, spread: [0.0, 1.0, 0.0], ..some }.for_bedrock(1);
        assert_eq!(["n", "x", "y", "v", "vx", "vy"].map(|n| value(&one, n)), [1.0, 0.0, 0.0, 0.0, 0.0, 2.0]);
        // One with a file is told what its file asks for, and no more.
        let file = Burst { given: Some(vec![("color.r".into(), 0.5)]), ..some_burst() }.for_bedrock(9);
        assert_eq!(file, "[{\"name\":\"variable.color.r\",\"value\":{\"type\":\"float\",\"value\":0.5}}]\n");
    }

    fn some_burst() -> Burst {
        Burst { id: "gems:ash".into(), tint: [1.0; 3], scale: 1.0, force: false, pos: [0.0; 3], spread: [0.0; 3], speed: 0.0, count: 1, given: None }
    }

    #[test]
    fn a_file_goes_to_bedrock_as_it_came() {
        use crate::plugin::particle_files::tests::file;
        let uv = j!({ "texture_width": 32, "texture_height": 16, "uv": [16, 0], "uv_size": [8, 8] });
        let parts = j!({ "minecraft:particle_appearance_billboard": { "size": [0.2, 0.2], "uv": uv }, "minecraft:particle_motion_collision": { "collision_radius": 0.1 } });
        let mut sheet = Image::new(32, 16);
        for (i, px) in sheet.rgba.chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(if (16..24).contains(&(i % 32)) && i < 8 * 32 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
        }
        let made = CustomParticle { file: Some(file(parts.clone(), j!({}))), ..declared("magic", sheet.encode_png()) };
        let kinds = check(vec![("gems".into(), made.clone())], &mut Vec::new());
        let k = &kinds[0];
        assert_eq!((k.side, k.frames, k.size[0], k.colour, k.glows), (8, 1, 0.4, [1.0, 0.0, 0.0], true));
        let mut files = Vec::new();
        bedrock_files(&kinds, &mut files);
        let effect: serde_json::Value = serde_json::from_slice(&files[0].1).unwrap();
        let about = &effect["particle_effect"]["description"];
        assert_eq!(
            (about["identifier"].as_str(), about["basic_render_parameters"]["texture"].as_str()),
            (Some("gems:magic"), Some("textures/particle/gems/magic"))
        );
        assert_eq!(effect["particle_effect"]["components"], parts, "also what only Bedrock's game knows");
        assert_eq!(
            (files[0].0.as_str(), &files[1]),
            ("particles/gems/magic.particle.json", &("textures/particle/gems/magic.png".to_string(), made.texture.clone()))
        );
        let wrong = |p: CustomParticle| read_whole(&p).err().unwrap_or_default();
        assert!(wrong(CustomParticle { file: Some(b"?".to_vec()), ..made.clone() }).contains("no JSON"));
        assert!(wrong(CustomParticle { texture: Image::new(513, 1).encode_png(), ..made }).contains("513x1"));
    }
}
