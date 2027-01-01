//! Models of items in a Java resource pack: what they are drawn with, taken together with all that they are made from
//! (`parent`), and how both games show that. In a slot Bedrock knows pictures only, so a model of boxes is drawn once as Java
//! shows it there; in a hand and on a head it is an attachable with the same boxes, held as the model's `display` says.

use crate::bedrock::hand::Thing;
use crate::game::mob::decor::display::ITEM_CONTEXTS;
use crate::plugin::in_hand::{Mat, apply, turn};
use crate::plugin::models::{Face, FaceTex};
use crate::plugin::trims::MATERIALS;
use crate::plugin::{java_pack, moving, plants};
use crate::plugin::whole::{Seen, drawn, lies};
use crate::skin::image::Image;
use serde_json::{Map, Value as Json, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

/// More boxes than this in one model are too many for a phone.
const MOST_BOXES: usize = 1024;
/// How wide one of a model's pictures is on Bedrock at most, and how high all of them are.
const WIDEST: u32 = 256;
const HIGHEST: u32 = 4096;
/// The largest side of a block's picture.
const LARGEST_TILE: u32 = 512;
/// How many models a model may be made from, one from the other.
const DEEPEST: usize = 32;

/// Where models and pictures are read.
pub struct Files<'a> {
    /// The files of all resource packs, by their path (`assets/minecraft/models/item/stick.json`).
    pub packs: &'a BTreeMap<String, Vec<u8>>,
    /// The game's own pictures by their name (`item/stick`), if there is one, and its models (`block/anvil.json`).
    pub games: &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync),
    /// Pictures that are others in other colours (`atlases/*.json`), as with the trims of armour: which one, and the lists of
    /// the colours it has and of those it gets.
    recoloured: BTreeMap<String, [String; 3]>,
    /// Pictures that models know by another name than their file's (`atlases/*.json` too): single ones, and what stands
    /// in place of a folder's name.
    renamed: BTreeMap<String, String>,
    folders: Vec<[String; 2]>,
}

/// More pictures made of others are not looked at.
const MOST_RECOLOURED: usize = 1 << 16;

/// A name with its namespace.
pub fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

impl<'a> Files<'a> {
    pub fn of(packs: &'a BTreeMap<String, Vec<u8>>, games: &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync)) -> Files<'a> {
        let mut recoloured = BTreeMap::new();
        // The game's own list has the trims on the icons of armour; some pieces have a darker one of the colour they are of.
        for piece in ["helmet", "chestplate", "leggings", "boots"] {
            let of = format!("minecraft:trims/items/{piece}_trim");
            for material in MATERIALS.iter().flat_map(|m| [m.to_string(), format!("{m}_darker")]) {
                let name = format!("{of}_{material}");
                if !Self::path("textures", &name, ".png").is_some_and(|path| packs.contains_key(&path)) {
                    recoloured.insert(name, [of.clone(), "minecraft:trim_base".into(), format!("minecraft:trim/{material}")]);
                }
            }
        }
        let atlases = packs.iter().filter(|(path, _)| path.split('/').nth(2) == Some("atlases") && path.ends_with(".json"));
        let read: Vec<Json> = atlases.filter_map(|(_, bytes)| serde_json::from_slice(bytes).ok()).collect();
        let (mut renamed, mut folders) = (BTreeMap::new(), Vec::new());
        for source in read.iter().filter_map(|a| a["sources"].as_array()).flatten() {
            let text = |key: &str| source[key].as_str();
            match text("type").map(|t| t.trim_start_matches("minecraft:")) {
                Some("directory") => {
                    let two = text("prefix").zip(text("source")).map(|(name, folder)| [name.to_string(), format!("{}/", folder.trim_end_matches('/'))]);
                    folders.extend(two.filter(|[name, folder]| name != folder));
                    continue;
                }
                Some("single") => {
                    renamed.extend(text("sprite").zip(text("resource")).map(|(name, file)| (full(name), full(file))));
                    continue;
                }
                _ => {}
            }
            let (Some(textures), Some(ways), Some(from)) = (source["textures"].as_array(), source["permutations"].as_object(), source["palette_key"].as_str())
            else {
                continue;
            };
            let between = source["separator"].as_str().unwrap_or("_");
            for texture in textures.iter().filter_map(Json::as_str).map(full) {
                for (name, to) in ways.iter().filter_map(|(name, to)| Some((name, to.as_str()?))) {
                    if recoloured.len() < MOST_RECOLOURED {
                        recoloured.insert(format!("{texture}{between}{name}"), [texture.clone(), full(from), full(to)]);
                    }
                }
            }
        }
        Files { packs, games, recoloured, renamed, folders }
    }

    fn path(kind: &str, id: &str, end: &str) -> Option<String> {
        let (ns, name) = id.split_once(':')?;
        Some(format!("assets/{ns}/{kind}/{name}{end}"))
    }

    fn json(&self, kind: &str, id: &str) -> Option<Json> {
        serde_json::from_slice(self.packs.get(&Self::path(kind, id, ".json")?)?).ok()
    }

    /// Whether a pack has a model of this name.
    pub fn has_model(&self, id: &str) -> bool {
        Self::path("models", id, ".json").is_some_and(|path| self.packs.contains_key(&path))
    }

    /// A picture by its name; of one that moves the first that is seen.
    pub fn picture(&self, id: &str) -> Option<Image> {
        let Some([of, from, to]) = self.recoloured.get(id) else { return self.file(id).or_else(|| self.by_other_name(id)) };
        let mut image = self.file(of)?;
        let colours = |list: &str| {
            let (ns, name) = list.split_once(':')?;
            self.file(&format!("{ns}:palettes/{name}")).or_else(|| self.file(list))
        };
        let (from, to) = (colours(from)?, colours(to)?);
        let ways: HashMap<[u8; 3], [u8; 4]> = from
            .rgba
            .chunks_exact(4)
            .zip(to.rgba.chunks_exact(4))
            .filter(|(f, _)| f[3] > 0)
            .map(|(f, t)| ([f[0], f[1], f[2]], [t[0], t[1], t[2], t[3]]))
            .collect();
        for pixel in image.rgba.chunks_exact_mut(4).filter(|p| p[3] > 0) {
            if let Some([r, g, b, a]) = ways.get(&[pixel[0], pixel[1], pixel[2]]) {
                pixel.copy_from_slice(&[*r, *g, *b, (*a as u16 * pixel[3] as u16 / 255) as u8]);
            }
        }
        Some(image)
    }

    /// A picture as a block of Bedrock's gets it (`moving::Tiles::add`): square, in this colour, and with all that it moves
    /// through if the packs say how.
    pub fn tile(&self, id: &str, colour: Option<[u8; 3]>) -> Option<Vec<u8>> {
        let dyed = |image: Image| match colour {
            Some(colour) => tinted(image, colour),
            None => image,
        };
        let moving = || {
            let path = Self::path("textures", id, ".png")?;
            let about = serde_json::from_slice(self.packs.get(&format!("{path}.mcmeta"))?).ok()?;
            let how = java_pack::moves(&about).filter(|how| moving::problem(Some(how)).is_none())?;
            let column = dyed(Image::decode_png_within(self.packs.get(&path)?, moving::MAX_HEIGHT).ok()?);
            moving::with_column(&column.encode_png(), &how)?.ok()
        };
        moving().or_else(|| {
            let image = dyed(self.picture(id)?);
            let side = image.w.max(image.h).min(LARGEST_TILE);
            if (image.w, image.h) == (side, side) {
                return Some(image.encode_png());
            }
            let mut out = Image::new(side, side);
            out.blit(&image, [0, 0, image.w, image.h], [0, 0, side, side], false);
            Some(out.encode_png())
        })
    }

    fn by_other_name(&self, id: &str) -> Option<Image> {
        if let Some(file) = self.renamed.get(id) {
            return self.file(file);
        }
        let (ns, name) = id.split_once(':')?;
        self.folders.iter().filter_map(|[of, folder]| Some(format!("{ns}:{folder}{}", name.strip_prefix(of.as_str())?))).find_map(|file| self.file(&file))
    }

    fn file(&self, id: &str) -> Option<Image> {
        let own = Self::path("textures", id, ".png").and_then(|path| self.packs.get(&path));
        let bytes = match own {
            Some(png) => Cow::Borrowed(png.as_slice()),
            None => Cow::Owned((self.games)(id.strip_prefix("minecraft:")?)?),
        };
        let image = Image::decode_png_within(&bytes, 8192).ok()?;
        let about = Self::path("textures", id, ".png.mcmeta").and_then(|path| serde_json::from_slice::<Json>(self.packs.get(&path)?).ok());
        let moves = about.as_ref().and_then(|a| a.get("animation"));
        if moves.is_none() && (own.is_some() || image.h <= image.w) {
            return Some(image);
        }
        let moves = moves.unwrap_or(&Json::Null);
        let side = |name: &str| moves[name].as_u64().map(|v| v as u32);
        // (Without a word on it each is a square.)
        let (w, h) = match (side("width"), side("height")) {
            (None, None) => (image.w.min(image.h), image.w.min(image.h)),
            (w, h) => (w.unwrap_or(image.w), h.unwrap_or(image.h)),
        };
        let (w, h) = (w.clamp(1, image.w), h.clamp(1, image.h));
        let first = moves["frames"].get(0).map_or(0, |f| f.as_u64().or(f["index"].as_u64()).unwrap_or(0)) as u32;
        let (across, down) = (image.w / w, image.h / h);
        let first = first % (across * down);
        let mut out = Image::new(w, h);
        out.blit(&image, [first % across * w, first / across * h, w, h], [0, 0, w, h], false);
        Some(out)
    }
}

/// How a model lies somewhere (`display`): turned, moved and made larger, in that order from the outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lies {
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub scale: [f32; 3],
}

/// How a model lies in each way a display shows an item (`ITEM_CONTEXTS`); `None`: straight.
pub type Ways = [Option<Lies>; ITEM_CONTEXTS.len()];

impl Default for Lies {
    fn default() -> Lies {
        Lies { rotation: [0.0; 3], translation: [0.0; 3], scale: [1.0; 3] }
    }
}

fn three(v: &Json) -> Option<[f32; 3]> {
    let a = v.as_array().filter(|a| a.len() == 3)?;
    let mut out = [0.0; 3];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x.as_f64().filter(|x| x.is_finite())? as f32;
    }
    Some(out)
}

impl Lies {
    fn read(v: &Json) -> Lies {
        Lies {
            rotation: three(&v["rotation"]).unwrap_or_default(),
            translation: three(&v["translation"]).unwrap_or_default().map(|v| v.clamp(-80.0, 80.0)),
            scale: three(&v["scale"]).unwrap_or([1.0; 3]).map(|v| v.clamp(-4.0, 4.0)),
        }
    }

    /// The other hand's: the client holds everything in it as in a mirror.
    fn mirrored(self) -> Lies {
        let ([x, y, z], [a, b, c]) = (self.rotation, self.translation);
        Lies { rotation: [x, -y, -z], translation: [-a, b, c], ..self }
    }
}

/// One box, in sixteenths of a block.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub from: [f32; 3],
    pub to: [f32; 3],
    /// How far it is turned round each axis (first round x, then y, then z), and round which point.
    pub turned: Option<([f32; 3], [f32; 3])>,
    pub faces: Vec<(Face, FaceTex)>,
    /// For each of its faces the side where a neighbour hides it (`cullface`), if it has one. Empty: none has.
    pub hidden: Vec<Option<Face>>,
    /// It is an edge of its block (`flint:edges`): beside the same block on this side it is not there.
    pub beside: Option<Face>,
}

#[derive(Clone, Debug)]
enum Body {
    /// Pictures one over the other, in one.
    Flat(Image),
    Boxes(Vec<Part>),
}

/// A model with all that it is made from.
#[derive(Clone, Debug)]
pub struct Shape {
    body: Body,
    /// The pictures its faces name.
    pictures: Vec<Image>,
    display: BTreeMap<String, Lies>,
    /// Held like a tool.
    pub handheld: bool,
    /// Lit from the front in slots, as flat things are.
    front: bool,
    /// The files that say how it is drawn on Bedrock are called so: they are the same for all of its kind.
    like: Option<&'static str>,
}

/// What a model says, with what the ones it is made from say.
#[derive(Default)]
struct Whole {
    textures: BTreeMap<String, String>,
    elements: Option<Json>,
    /// What only our companion mod and Bedrock draw (`flint:edges`): a plain Java game reads over it.
    edges: Option<Json>,
    display: Map<String, Json>,
    light: Option<String>,
    /// Whether its corners are darker where blocks meet, if it says.
    corners: Option<bool>,
    flat: bool,
    handheld: bool,
}

impl Whole {
    /// The picture behind a name of its own (`#side`), or of this name.
    fn picture(&self, key: &str) -> Option<String> {
        let mut key = key;
        for _ in 0..DEEPEST {
            match key.strip_prefix('#') {
                Some(other) => key = self.textures.get(other)?,
                None => return Some(full(key)),
            }
        }
        None
    }

    /// The faces of one of its boxes that have a picture: that, the colour it is taken times (`tintindex`), which part of it,
    /// and how far that is turned.
    fn faces<'a>(&'a self, element: &'a Json, from: [f32; 3], to: [f32; 3]) -> impl Iterator<Item = (Face, String, Option<i64>, [f32; 4], u16)> + 'a {
        element["faces"].as_object().into_iter().flatten().filter_map(move |(side, f)| {
            let (face, said) = (Face::named(side)?, f["texture"].as_str()?);
            // (A key may be written without its `#`.)
            let of = self.picture(said).filter(|_| said.starts_with('#')).or_else(|| self.picture(&format!("#{said}"))).or_else(|| self.picture(said))?;
            let given = f["uv"].as_array().filter(|a| a.len() == 4).map(|a| [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap_or(0.0) as f32));
            let uv = given.unwrap_or_else(|| face.default_uv(from, to)).map(|v| v.clamp(0.0, 16.0));
            let rotation = (f["rotation"].as_i64().unwrap_or(0).rem_euclid(360) / 90 * 90) as u16;
            Some((face, of, f["tintindex"].as_i64(), uv, rotation))
        })
    }
}

/// What a model calls its edges.
const EDGES: &str = "flint:edges";

/// A block's model: its boxes, and what is on them by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Boxes {
    pub parts: Vec<Part>,
    /// The pictures its faces name, each with the colour it is taken times (`tintindex`).
    pub pictures: Vec<(String, Option<i64>)>,
    /// That of the bits that fly when it breaks.
    pub bits: Option<String>,
    /// Darker in its corners where blocks meet.
    pub corners: bool,
}

impl Boxes {
    /// The model `id` of a block.
    pub fn read(id: &str, files: &Files) -> Result<Boxes, String> {
        let w = whole(id, files)?;
        let list = |all: &'_ Option<Json>| all.as_ref().and_then(Json::as_array).cloned().unwrap_or_default();
        let (elements, edges) = (list(&w.elements), list(&w.edges));
        if elements.len() + edges.len() > MOST_BOXES {
            return Err(format!("its model \"{id}\" has more than {MOST_BOXES} boxes"));
        }
        let mut out = Boxes { bits: w.picture("#particle"), corners: w.corners.unwrap_or(true), ..Boxes::default() };
        let beside = |e: &Json| e["beside"].as_str().and_then(Face::named);
        let edges = edges.iter().filter_map(|e| Some((e, Some(beside(e)?))));
        for (e, beside) in elements.iter().map(|e| (e, None)).chain(edges) {
            let (Some(from), Some(to)) = (three(&e["from"]), three(&e["to"])) else { continue };
            let mut faces = Vec::new();
            // (In one order, so that two that say the same are the same.)
            let mut said: Vec<_> = w.faces(e, from, to).collect();
            said.sort_by_key(|f| f.0 as u8);
            let hidden = said.iter().map(|f| Face::named(e["faces"][f.0.java()]["cullface"].as_str()?)).collect();
            for (face, of, tint, uv, rotation) in said {
                let one = (of, tint.filter(|t| *t >= 0));
                let key = out.pictures.iter().position(|p| *p == one).unwrap_or_else(|| {
                    out.pictures.push(one);
                    out.pictures.len() - 1
                });
                faces.push((face, FaceTex { key, uv, rotation }));
            }
            out.parts.push(Part { from, to, turned: None, faces, hidden, beside }.turned(&e["rotation"]));
        }
        Ok(out)
    }

    /// Whether both are drawn alike. (Of the game's own not all is known of the bits, nor of what hides a face. And a plant that
    /// bends in the wind is as the game's, which bends as well.)
    pub fn is_like(&self, o: &Boxes) -> bool {
        let seen = |p: &Part, o: &Part| p.from == o.from && p.to == o.to && p.turned == o.turned && p.faces == o.faces && p.beside == o.beside;
        let same = |a: &str, b: &str| plants::at_rest(a) == plants::at_rest(b);
        self.parts.len() == o.parts.len()
            && self.parts.iter().zip(&o.parts).all(|(p, o)| seen(p, o))
            && self.pictures.len() == o.pictures.len()
            && self.pictures.iter().zip(&o.pictures).all(|(a, b)| same(&a.0, &b.0) && a.1 == b.1)
            && self.corners == o.corners
            && self.bits.as_deref().zip(o.bits.as_deref()).is_none_or(|(a, b)| same(a, b))
    }
}

/// The game's own tools, which are held as such.
pub fn is_held(item: &str) -> bool {
    const ENDS: [&str; 8] = ["_sword", "_pickaxe", "_axe", "_shovel", "_hoe", "_rod", "_on_a_stick", "stick"];
    ENDS.iter().any(|end| item.ends_with(end)) || matches!(item, "bone" | "mace" | "debug_stick")
}

/// The two pictures of those of the game's own items that have a part in a colour of its own.
fn layers(item: &str) -> Option<[String; 2]> {
    let of = |under: &str, over: &str| Some([format!("item/{under}"), format!("item/{over}")]);
    match item {
        "potion" | "splash_potion" | "lingering_potion" => of("potion_overlay", item),
        "tipped_arrow" => of("tipped_arrow_head", "tipped_arrow_base"),
        "firework_star" => of(item, "firework_star_overlay"),
        "wolf_armor_dyed" => of("wolf_armor", "wolf_armor_overlay"),
        _ if item.starts_with("leather_") => of(item, &format!("{item}_overlay")),
        _ => None,
    }
}

/// Models of the game's own: those that most others are made from are told here, so that nothing needs to be fetched for them.
/// Without the game's files the others are what they mostly are.
fn known(id: &str, files: &Files) -> Option<Json> {
    let name = id.strip_prefix("minecraft:")?;
    let has = |picture: &str| files.picture(&full(picture)).is_some();
    let one = |v: f32| [v, v, v];
    let sides = |down: &str, up: &str, north: &str, south: &str, west: &str, east: &str| json!({ "parent": "block/cube", "textures": { "down": down, "up": up, "north": north, "south": south, "west": west, "east": east } });
    let read = |name: &str| serde_json::from_slice::<Json>(&(files.games)(&format!("{name}.json"))?).ok();
    let made = match name {
        "item/generated" | "builtin/generated" => json!({ "gui_light": "front", "display": {
            "ground": { "translation": [0, 2, 0], "scale": one(0.5) },
            "head": { "rotation": [0, 180, 0], "translation": [0, 13, 7] },
            "thirdperson_righthand": { "translation": [0, 3, 1], "scale": one(0.55) },
            "firstperson_righthand": { "rotation": [0, -90, 25], "translation": [1.13, 3.2, 1.13], "scale": one(0.68) },
            "fixed": { "rotation": [0, 180, 0] },
        } }),
        "item/handheld" | "item/handheld_mace" => json!({ "parent": "item/generated", "display": {
            "thirdperson_righthand": { "rotation": [0, -90, 55], "translation": [0, 4, 0.5], "scale": one(0.85) },
            "thirdperson_lefthand": { "rotation": [0, 90, -55], "translation": [0, 4, 0.5], "scale": one(0.85) },
            "firstperson_righthand": { "rotation": [0, -90, 25], "translation": [1.13, 3.2, 1.13], "scale": one(0.68) },
            "firstperson_lefthand": { "rotation": [0, 90, -25], "translation": [1.13, 3.2, 1.13], "scale": one(0.68) },
        } }),
        "item/handheld_rod" => json!({ "parent": "item/handheld", "display": {
            "thirdperson_righthand": { "rotation": [0, 90, 55], "translation": [0, 4, 2.5], "scale": one(0.85) },
            "thirdperson_lefthand": { "rotation": [0, -90, -55], "translation": [0, 4, 2.5], "scale": one(0.85) },
            "firstperson_righthand": { "rotation": [0, 90, 25], "translation": [0, 1.6, 0.8], "scale": one(0.68) },
            "firstperson_lefthand": { "rotation": [0, -90, -25], "translation": [0, 1.6, 0.8], "scale": one(0.68) },
        } }),
        "block/block" => json!({ "gui_light": "side", "display": {
            "gui": { "rotation": [30, 225, 0], "scale": one(0.625) },
            "ground": { "translation": [0, 3, 0], "scale": one(0.25) },
            "fixed": { "scale": one(0.5) },
            "thirdperson_righthand": { "rotation": [75, 45, 0], "translation": [0, 2.5, 0], "scale": one(0.375) },
            "firstperson_righthand": { "rotation": [0, 45, 0], "scale": one(0.4) },
            "firstperson_lefthand": { "rotation": [0, 225, 0], "scale": one(0.4) },
        } }),
        "block/cube" => {
            let faces: Map<String, Json> =
                ["down", "up", "north", "south", "west", "east"].map(|f| (f.to_string(), json!({ "texture": format!("#{f}") }))).into_iter().collect();
            json!({ "parent": "block/block", "elements": [{ "from": [0, 0, 0], "to": [16, 16, 16], "faces": faces }] })
        }
        // (Nearly the next ones: with some of the pictures turned or mirrored.)
        "block/cube_mirrored_all" | "block/cube_column_horizontal" if let Some(model) = read(name) => model,
        "block/cube_all" | "block/cube_mirrored_all" => sides("#all", "#all", "#all", "#all", "#all", "#all"),
        "block/cube_column" | "block/cube_column_horizontal" => sides("#end", "#end", "#side", "#side", "#side", "#side"),
        "block/cube_bottom_top" => sides("#bottom", "#top", "#side", "#side", "#side", "#side"),
        "block/cube_top" => sides("#side", "#top", "#side", "#side", "#side", "#side"),
        "block/orientable" => sides("#top", "#top", "#front", "#side", "#side", "#side"),
        "block/orientable_with_bottom" => sides("#bottom", "#top", "#front", "#side", "#side", "#side"),
        "block/orientable_vertical" => sides("#side", "#front", "#side", "#side", "#side", "#side"),
        _ => match name.split_once('/')? {
            ("item", item) if layers(item).is_some_and(|of| of.iter().all(|p| has(p))) => {
                let [under, over] = layers(item)?;
                json!({ "parent": "item/generated", "textures": { "layer0": under, "layer1": over } })
            }
            _ if let Some(model) = read(name) => model,
            ("item", item) if has(name) => json!({ "parent": if is_held(item) { "item/handheld" } else { "item/generated" }, "textures": { "layer0": name } }),
            ("block", _) if has(name) => json!({ "parent": "block/cube_all", "textures": { "all": name } }),
            _ => return None,
        },
    };
    Some(made)
}

fn whole(id: &str, files: &Files) -> Result<Whole, String> {
    let mut out = Whole::default();
    let mut id = full(id);
    for _ in 0..DEEPEST {
        let (_, name) = id.split_once(':').unwrap_or_default();
        out.flat |= matches!(name, "builtin/generated" | "item/generated") && out.elements.is_none();
        out.handheld |= name.starts_with("item/handheld");
        if name == "builtin/entity" {
            // What the game draws by itself: chests, banners, heads. Bedrock's does as well.
            return Err(String::new());
        }
        let model = match files.json("models", &id).or_else(|| known(&id, files)) {
            Some(model) => model,
            // (Java's game takes its cube for what is missing in place of the one it would be made from: only the boxes of that.)
            None if out.elements.is_some() => return Ok(out),
            None => return Err(format!("there is no model \"{id}\"")),
        };
        for (key, texture) in model["textures"].as_object().into_iter().flatten() {
            // (Newer ones may say more of a picture than its name.)
            if let Some(name) = texture.as_str().or(texture["sprite"].as_str()) {
                out.textures.entry(key.clone()).or_insert_with(|| name.to_string());
            }
        }
        if out.elements.is_none() && model["elements"].is_array() {
            out.elements = Some(model["elements"].clone());
            out.edges = model[EDGES].is_array().then(|| model[EDGES].clone());
        }
        for (place, how) in model["display"].as_object().into_iter().flatten() {
            out.display.entry(place.clone()).or_insert_with(|| how.clone());
        }
        out.light = out.light.or_else(|| model["gui_light"].as_str().map(str::to_string));
        out.corners = out.corners.or_else(|| model["ambientocclusion"].as_bool());
        match model["parent"].as_str() {
            Some(parent) => id = full(parent),
            None => return Ok(out),
        }
    }
    Err(format!("its model is made from more than {DEEPEST} others"))
}

/// A picture with each of its colours taken times another.
fn tinted(mut image: Image, [r, g, b]: [u8; 3]) -> Image {
    for px in image.rgba.chunks_exact_mut(4) {
        for (have, by) in px.iter_mut().zip([r, g, b]) {
            *have = (*have as u16 * by as u16 / 255) as u8;
        }
    }
    image
}

/// A colour for each `tintindex`.
pub type Tints = Vec<[u8; 3]>;

impl Shape {
    /// The model `id`, drawn with these colours.
    pub fn read(id: &str, tints: &Tints, files: &Files) -> Result<Shape, String> {
        // (The look of nothing at all, which packs give to things that are not to be seen.)
        if id == "minecraft:item/air" {
            return Ok(Shape {
                body: Body::Flat(Image::new(16, 16)),
                pictures: Vec::new(),
                display: BTreeMap::new(),
                handheld: false,
                front: true,
                like: None,
            });
        }
        let w = whole(id, files)?;
        let tint = |index: i64| usize::try_from(index).ok().and_then(|i| tints.get(i)).copied().filter(|t| *t != [255; 3]);
        let display: BTreeMap<String, Lies> = w.display.iter().map(|(place, how)| (place.clone(), Lies::read(how))).collect();
        let front = w.light.as_deref() == Some("front");
        let Some(elements) = w.elements.as_ref().and_then(Json::as_array).filter(|e| !e.is_empty()) else {
            if !w.flat {
                // Packs hide things with models without anything; one of the game's own is drawn by the game itself.
                let nothing = || Shape { body: Body::Flat(Image::new(16, 16)), pictures: Vec::new(), display, handheld: false, front, like: None };
                return files.has_model(&full(id)).then(nothing).ok_or_else(String::new);
            }
            let mut layers = Vec::new();
            for i in 0.. {
                let key = format!("layer{i}");
                let Some(said) = w.textures.get(&key) else { break };
                let picture = w
                    .picture(said)
                    .and_then(|name| files.picture(&name))
                    .ok_or_else(|| format!("there is no picture \"{said}\", which its model \"{id}\" names"))?;
                layers.push(match tint(i) {
                    Some(colour) => tinted(picture, colour),
                    None => picture,
                });
            }
            let flat = one_over_the_other(&layers).ok_or_else(|| format!("its model \"{id}\" names no picture"))?;
            return Ok(Shape { body: Body::Flat(flat), pictures: Vec::new(), display, handheld: w.handheld, front, like: None });
        };
        if elements.len() > MOST_BOXES {
            return Err(format!("its model \"{id}\" has more than {MOST_BOXES} boxes"));
        }
        let mut pictures: Vec<Image> = Vec::new();
        let mut seen: Vec<(String, Option<[u8; 3]>)> = Vec::new();
        let mut parts = Vec::with_capacity(elements.len());
        for e in elements {
            let (Some(from), Some(to)) = (three(&e["from"]), three(&e["to"])) else { continue };
            let mut faces = Vec::new();
            for (face, of, index, uv, rotation) in w.faces(e, from, to) {
                let colour = index.and_then(tint);
                let key = match seen.iter().position(|s| s.0 == of && s.1 == colour) {
                    Some(k) => k,
                    None => {
                        let picture = files.picture(&of).ok_or_else(|| format!("there is no picture \"{of}\", which its model \"{id}\" names"))?;
                        pictures.push(match colour {
                            Some(colour) => tinted(picture, colour),
                            None => picture,
                        });
                        seen.push((of, colour));
                        seen.len() - 1
                    }
                };
                faces.push((face, FaceTex { key, uv, rotation }));
            }
            parts.push(Part { from, to, turned: None, faces, hidden: Vec::new(), beside: None }.turned(&e["rotation"]));
        }
        Ok(Shape { body: Body::Boxes(parts), pictures, display, handheld: w.handheld, front, like: None })
    }

    /// A player's head with this skin (64x64), as the game draws one that is an item: it looks south (`item/template_skull`).
    pub fn head(skin: &Image) -> Shape {
        // What is worn over the head stands a quarter of a pixel off it, and has its picture further right.
        let part = |off: f32, u: f32| {
            let uv = [
                (Face::West, [0.0, 2.0, 2.0, 4.0]),
                (Face::South, [2.0, 2.0, 4.0, 4.0]),
                (Face::East, [4.0, 2.0, 6.0, 4.0]),
                (Face::North, [6.0, 2.0, 8.0, 4.0]),
            ];
            // (The one below has its upper edge at the back.)
            let ends = [(Face::Up, [2.0, 0.0, 4.0, 2.0]), (Face::Down, [4.0, 2.0, 6.0, 0.0])];
            let faces = uv.into_iter().chain(ends).map(|(face, [a, b, c, d])| (face, FaceTex { key: 0, uv: [a + u, b, c + u, d], rotation: 0 }));
            Part { from: [4.0 - off, -off, 4.0 - off], to: [12.0 + off, 8.0 + off, 12.0 + off], turned: None, faces: faces.collect(), hidden: Vec::new(), beside: None }
        };
        // (Of the skin only this much is needed.)
        let mut picture = Image::new(64, 64);
        picture.blit(skin, [0, 0, 64, 16], [0, 0, 64, 16], false);
        let lies = |rotation: [f32; 3], up: f32, scale: f32| Lies { rotation, translation: [0.0, up, 0.0], scale: [scale; 3] };
        let display = [
            ("gui", lies([30.0, 45.0, 0.0], 3.0, 1.0)),
            ("fixed", lies([0.0, 180.0, 0.0], 4.0, 1.0)),
            ("on_shelf", lies([0.0; 3], 8.0, 2.0)),
            ("ground", lies([0.0; 3], 3.0, 0.5)),
            ("thirdperson_righthand", lies([45.0, 45.0, 0.0], 3.0, 0.5)),
            // (Java draws one that is worn round the player's own, 19/16 as large: `CustomHeadLayer`.)
            ("head", lies([0.0, 180.0, 0.0], 8.8, 1.9)),
        ];
        let display = display.map(|(place, lies)| (place.to_string(), lies)).into();
        Shape {
            body: Body::Boxes(vec![part(0.0, 0.0), part(0.25, 8.0)]),
            pictures: vec![picture],
            display,
            handheld: false,
            front: false,
            like: Some("flint_head"),
        }
    }

    /// Several as one (`composite`).
    pub fn together(mut all: Vec<Shape>) -> Option<Shape> {
        if all.len() < 2 {
            return all.pop();
        }
        let flat = |s: &Shape| match &s.body {
            Body::Flat(image) => Some(image.clone()),
            Body::Boxes(_) => None,
        };
        let pictures: Vec<Image> = all.iter().filter_map(flat).collect();
        if pictures.len() == all.len() {
            let body = Body::Flat(one_over_the_other(&pictures)?);
            return Some(Shape { body, ..all.swap_remove(0) });
        }
        let mut out: Option<Shape> = None;
        for one in all {
            let Body::Boxes(mut parts) = one.body else { continue };
            match &mut out {
                Some(Shape { body: Body::Boxes(have), pictures, .. }) => {
                    parts.iter_mut().flat_map(|p| &mut p.faces).for_each(|(_, tex)| tex.key += pictures.len());
                    have.extend(parts);
                    pictures.extend(one.pictures);
                }
                _ => out = Some(Shape { body: Body::Boxes(parts), ..one }),
            }
        }
        out
    }

    /// What is seen of it in a slot, as a PNG.
    pub fn icon(&self) -> Vec<u8> {
        let parts = match &self.body {
            Body::Flat(image) => return image.encode_png(),
            Body::Boxes(parts) => parts,
        };
        let lies = self.display.get("gui").copied().unwrap_or_default();
        let faces = parts.iter().flat_map(|p| p.faces.iter().map(|(face, tex)| p.seen(*face, tex, &lies, self.front))).collect();
        drawn(faces, &self.pictures, [0.0; 2], 16.0)
    }

    /// Whether Bedrock has to be told how it is held: anything but a flat picture that lies in the hand as the game's do.
    pub fn needs_telling(&self) -> bool {
        let usual =
            |lies: &Lies, how: [([f32; 3], [f32; 3], f32); 2]| how.iter().any(|(r, t, s)| *lies == Lies { rotation: *r, translation: *t, scale: [*s; 3] });
        matches!(self.body, Body::Boxes(_))
            || !self
                .display
                .get("thirdperson_righthand")
                .is_none_or(|lies| usual(lies, [([0.0; 3], [0.0, 3.0, 1.0], 0.55), ([0.0, -90.0, 55.0], [0.0, 4.0, 0.5], 0.85)]))
    }

    /// What an entity of Flint's own shows of it where a display does (`bedrock::hand`), if it is made of boxes: a flat picture is
    /// held by what holds the game's own. `picture` is the file of its pictures, without its ending.
    pub fn stands(&self, picture: String) -> Option<Thing> {
        let Body::Boxes(parts) = &self.body else { return None };
        let sheet = Sheet::of(parts, &self.pictures);
        Some(Thing { picture, tiles: sheet.tiles.len(), clear: sheet.clear(), cubes: sheet.cubes(parts, true) })
    }

    /// All its pictures in one file.
    pub fn sheet(&self) -> Vec<u8> {
        self.with_sheet(|_, sheet| sheet.image.encode_png())
    }

    fn with_sheet<T>(&self, f: impl FnOnce(&[Part], &Sheet) -> T) -> T {
        let (parts, pictures) = match &self.body {
            Body::Flat(image) => (Cow::Owned(thick(image)), std::slice::from_ref(image)),
            Body::Boxes(parts) => (Cow::Borrowed(parts), self.pictures.as_slice()),
        };
        f(&parts, &Sheet::of(&parts, pictures))
    }

    /// How it lies in each of a display's ways to show an item, if its model says.
    pub fn ways(&self) -> Ways {
        ITEM_CONTEXTS.map(|place| {
            let of = |place: &str| self.display.get(place).copied();
            match place.strip_suffix("_lefthand") {
                Some(person) => of(place).or_else(|| of(&format!("{person}_righthand"))).map(Lies::mirrored),
                None => of(place),
            }
        })
    }

    /// The files of Bedrock's pack that draw it in hands and on heads: `name` is what they are called, `item` the item that is
    /// drawn so, `picture` the file of its pictures (`sheet`).
    pub fn bedrock_files(&self, name: &str, item: &str, picture: &str, files: &mut Vec<(String, Vec<u8>)>) {
        let drawn = self.like.unwrap_or(name);
        let (geometry, clear) = self.with_sheet(|parts, sheet| (sheet.geometry(drawn, parts), sheet.clear()));
        let mut push = |path: String, bytes: Vec<u8>| files.push((path, bytes));
        push(format!("models/entity/{drawn}.geo.json"), geometry.to_string().into_bytes());
        push(format!("animations/{drawn}.json"), self.animations(drawn).to_string().into_bytes());
        let material = if clear { "entity_alphablend" } else { "entity_alphatest" };
        let when: Vec<Json> = POSES.iter().map(|p| json!({ p.name: p.when })).collect();
        let animations: Map<String, Json> = POSES.iter().map(|p| (p.name.to_string(), json!(format!("animation.{drawn}.{}", p.name)))).collect();
        let attachable = json!({
            "format_version": "1.10.0",
            "minecraft:attachable": { "description": {
                "identifier": item,
                "materials": { "default": material, "enchanted": "entity_alphatest_glint" },
                "textures": { "default": picture, "enchanted": "textures/misc/enchanted_item_glint" },
                "geometry": { "default": format!("geometry.{drawn}") },
                "animations": animations,
                "scripts": { "animate": when },
                "render_controllers": ["controller.render.item_default"],
            } },
        });
        push(format!("attachables/{name}.json"), attachable.to_string().into_bytes());
    }

    /// How it is held, by where it is (`POSES`).
    fn animations(&self, name: &str) -> Json {
        let of = |place: &str| self.display.get(place).copied();
        let mut all = Map::new();
        for p in &POSES {
            let lies = match p.place {
                // (Without a word on the left hand it holds things as the right one does.)
                "thirdperson_lefthand" | "firstperson_lefthand" => of(p.place).or_else(|| of(&p.place.replace("left", "right"))).unwrap_or_default().mirrored(),
                place => of(place).unwrap_or_default(),
            };
            let ([rx, ry, rz], [x, y, z]) = (lies.rotation, lies.translation);
            let size = p.size;
            let mut bones = json!({
                "held": { "rotation": p.rotation, "position": p.position, "scale": p.scale },
                "held_x": { "rotation": [round(-rx), 0.0, 0.0], "position": ([-x * size, y * size, z * size * p.depth].map(round)) },
                "held_y": { "rotation": [0.0, round(-ry), 0.0] },
                "held_z": { "rotation": [0.0, 0.0, round(rz)], "scale": lies.scale.map(|v| round(v * size)) },
            });
            if p.place.is_empty() {
                bones = json!({ "held": { "scale": 0 } });
            }
            all.insert(format!("animation.{name}.{}", p.name), json!({ "loop": true, "bones": bones }));
        }
        json!({ "format_version": "1.8.0", "animations": all })
    }
}

/// Where Bedrock draws an attachable, and how to get from there to where Java starts from: worked out from the way both games
/// go from the arm to the item (`in_hand`) for the first two and the head. Through the player's own eyes it is what those found
/// who bring Java's packs to Bedrock (GeyserMC's converter has the same).
struct Pose {
    name: &'static str,
    /// The part of `display` it follows. "": nothing is seen there.
    place: &'static str,
    when: &'static str,
    rotation: [i32; 3],
    position: [f32; 3],
    scale: f32,
    /// How large a sixteenth of a block is there.
    size: f32,
    depth: f32,
}

const POSES: [Pose; 6] = [
    Pose {
        name: "right",
        place: "thirdperson_righthand",
        when: "c.item_slot == 'main_hand' && !c.is_first_person",
        rotation: [90, 0, 0],
        position: [0.0, 13.0, -3.0],
        scale: 1.0,
        size: 1.0,
        depth: 1.0,
    },
    Pose {
        name: "left",
        place: "thirdperson_lefthand",
        when: "c.item_slot == 'off_hand' && !c.is_first_person",
        rotation: [90, 0, 0],
        position: [0.0, 13.0, -3.0],
        scale: 1.0,
        size: 1.0,
        depth: 1.0,
    },
    Pose {
        name: "own_right",
        place: "firstperson_righthand",
        when: "c.item_slot == 'main_hand' && c.is_first_person",
        rotation: [90, 60, -40],
        position: [4.0, 10.0, 4.0],
        scale: 1.5,
        size: 1.0,
        depth: -1.0,
    },
    Pose {
        name: "own_left",
        place: "firstperson_lefthand",
        when: "c.item_slot == 'off_hand' && c.is_first_person",
        rotation: [90, 60, -40],
        position: [4.0, 10.0, 4.0],
        scale: 1.5,
        size: 1.0,
        depth: -1.0,
    },
    Pose {
        name: "worn",
        place: "head",
        when: "c.item_slot == 'head' && !c.is_first_person",
        rotation: [0, 0, 0],
        position: [0.0, 19.9, 0.0],
        scale: 1.0,
        size: 0.625,
        depth: 1.0,
    },
    Pose {
        name: "own_worn",
        place: "",
        when: "c.item_slot == 'head' && c.is_first_person",
        rotation: [0, 0, 0],
        position: [0.0, 0.0, 0.0],
        scale: 1.0,
        size: 1.0,
        depth: 1.0,
    },
];

/// As it is written to a file, with nothing behind that nobody can see.
fn round(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0 + 0.0
}

/// Pictures laid one over the other, each made as large as the largest.
fn one_over_the_other(layers: &[Image]) -> Option<Image> {
    let side = layers.iter().map(|i| i.w.max(i.h)).max()?;
    if let [only] = layers
        && only.w == only.h
    {
        return Some(only.clone());
    }
    let mut out = Image::new(side, side);
    for layer in layers {
        let mut full = Image::new(side, side);
        full.blit(layer, [0, 0, layer.w, layer.h], [0, 0, side, side], false);
        lay(&mut out, &full);
    }
    Some(out)
}

/// A picture with another one over it, as large as the larger of the two.
pub fn over(under: Image, picture: &Image) -> Image {
    let (w, h) = (under.w.max(picture.w), under.h.max(picture.h));
    let large = |i: &Image| {
        let mut out = Image::new(w, h);
        out.blit(i, [0, 0, i.w, i.h], [0, 0, w, h], false);
        out
    };
    let mut out = large(&under);
    lay(&mut out, &large(picture));
    out
}

/// Draw a picture over one of the same size.
fn lay(under: &mut Image, picture: &Image) {
    for (have, new) in under.rgba.chunks_exact_mut(4).zip(picture.rgba.chunks_exact(4)) {
        let (a, b) = (new[3] as u32, have[3] as u32);
        let all = a * 255 + b * (255 - a);
        if all == 0 {
            continue;
        }
        for (h, n) in have.iter_mut().zip(new).take(3) {
            *h = ((*n as u32 * a * 255 + *h as u32 * b * (255 - a)) / all) as u8;
        }
        have[3] = (all / 255) as u8;
    }
}

/// A flat picture as the game makes a thing of it: as thick as a sixteenth of a block, with a rim round what is drawn. (Without
/// the rim if that would be too much for a phone.)
fn thick(image: &Image) -> Vec<Part> {
    let (w, h) = (image.w as i32, image.h as i32);
    let (px, py) = (16.0 / w as f32, 16.0 / h as f32);
    let there = |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && image.get(x as u32, y as u32)[3] >= 26;
    let part = |x: i32, y: i32, wide: i32, high: i32, faces: &[Face]| {
        let (left, top) = (x as f32 * px, y as f32 * py);
        let (right, bottom) = (left + wide as f32 * px, top + high as f32 * py);
        let uv = |face: &Face| if *face == Face::North { [right, top, left, bottom] } else { [left, top, right, bottom] };
        let faces = faces.iter().map(|f| (*f, FaceTex { key: 0, uv: uv(f), rotation: 0 })).collect();
        Part { from: [left, 16.0 - bottom, 7.5], to: [right, 16.0 - top, 8.5], turned: None, faces, hidden: Vec::new(), beside: None }
    };
    let mut parts = vec![part(0, 0, w, h, &[Face::North, Face::South])];
    // Each edge of what is drawn, as long as it goes on.
    let mut edges = |across: bool, long: i32, wide: i32| {
        for a in 0..wide {
            for (step, face) in if across { [(-1, Face::Up), (1, Face::Down)] } else { [(-1, Face::West), (1, Face::East)] } {
                let edge = |i: i32| if across { there(i, a) && !there(i, a + step) } else { there(a, i) && !there(a + step, i) };
                let mut i = 0;
                while i < long {
                    let n = (i..long).take_while(|&k| edge(k)).count() as i32;
                    if n > 0 {
                        parts.push(if across { part(i, a, n, 1, &[face]) } else { part(a, i, 1, n, &[face]) });
                    }
                    i += n.max(1);
                }
            }
        }
    };
    edges(true, w, h);
    edges(false, h, w);
    if parts.len() > 2 * MOST_BOXES {
        parts.truncate(1);
    }
    parts
}

impl Part {
    /// The same, turned as an element's `rotation` says.
    fn turned(mut self, r: &Json) -> Part {
        let angle = |name: &str| r[name].as_f64().unwrap_or(0.0) as f32;
        let origin = three(&r["origin"]).unwrap_or([8.0; 3]);
        let axis = r["axis"].as_str().and_then(|a| ["x", "y", "z"].iter().position(|x| *x == a));
        let turns = match axis {
            Some(axis) => std::array::from_fn(|i| if i == axis { angle("angle") } else { 0.0 }),
            None => [angle("x"), angle("y"), angle("z")],
        };
        if turns == [0.0; 3] {
            return self;
        }
        // Made longer both ways across the axis, so that it reaches the edges of its block again.
        if let (Some(axis), true) = (axis, r["rescale"].as_bool().unwrap_or(false)) {
            let by = 1.0 / turns[axis].to_radians().cos().abs().max(0.1);
            for i in (0..3).filter(|i| *i != axis) {
                self.from[i] = origin[i] + (self.from[i] - origin[i]) * by;
                self.to[i] = origin[i] + (self.to[i] - origin[i]) * by;
            }
        }
        self.turned = Some((turns, origin));
        self
    }

    /// A face as it is seen in a slot.
    fn seen<'a>(&self, face: Face, tex: &'a FaceTex, how: &Lies, front: bool) -> Seen<'a> {
        let [(across, back), (along, up)] = lies(face);
        let through = 3 - across - along;
        let far = matches!(face, Face::Up | Face::South | Face::East);
        let mut corner = [0.0; 3];
        corner[through] = if far { self.to[through] } else { self.from[through] };
        corner[across] = if back { self.to[across] } else { self.from[across] };
        corner[along] = if up { self.to[along] } else { self.from[along] };
        let (mut right, mut down, mut out) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        right[across] = (self.to[across] - self.from[across]) * if back { -1.0 } else { 1.0 };
        down[along] = (self.to[along] - self.from[along]) * if up { -1.0 } else { 1.0 };
        out[through] = if far { 1.0 } else { -1.0 };
        if let Some((turns, o)) = self.turned {
            let m = by_all(turns);
            let from_there = apply(m, std::array::from_fn(|i| corner[i] - o[i]));
            corner = std::array::from_fn(|i| from_there[i] + o[i]);
            (right, down, out) = (apply(m, right), apply(m, down), apply(m, out));
        }
        let m = turn(how.rotation);
        let sized = |v: [f32; 3]| apply(m, std::array::from_fn(|i| v[i] * how.scale[i]));
        let at = sized(corner.map(|v| v - 8.0));
        let shade = if front { 1.0 } else { lit(apply(m, out)) };
        Seen { corner: std::array::from_fn(|i| at[i] + how.translation[i]), right: sized(right), down: sized(down), shade, tex }
    }
}

/// Round x, then y, then z.
fn by_all([x, y, z]: [f32; 3]) -> Mat {
    let (a, b, c) = (turn([x, 0.0, 0.0]), turn([0.0, y, 0.0]), turn([0.0, 0.0, z]));
    let times = |a: Mat, b: Mat| -> Mat { std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum())) };
    times(c, times(b, a))
}

/// How bright a side is in a slot that looks this way (to the right, up, towards who sees it): the two lamps that
/// the game has for things of boxes in its screens. (Measured in 26.4: a white block is at 1, 0.65 and 0.4.)
fn lit(way: [f32; 3]) -> f32 {
    let from = |lamp: [f32; 3]| (0..3).map(|i| lamp[i] * way[i]).sum::<f32>().max(0.0);
    (0.4 + 0.6 * (from([-0.9334, 0.2627, -0.2443]) + from([-0.1036, 0.9766, 0.1884]))).min(1.0)
}

/// A model's pictures one under the other, all as large, each turned the way faces want it: Bedrock does not turn them.
struct Sheet {
    image: Image,
    /// Which picture, and whether it is turned by a quarter.
    tiles: Vec<(usize, u16)>,
}

impl Sheet {
    fn of(parts: &[Part], pictures: &[Image]) -> Sheet {
        let mut tiles: Vec<(usize, u16)> = Vec::new();
        for (_, tex) in parts.iter().flat_map(|p| &p.faces) {
            let tile = Sheet::tile(tex);
            if !tiles.contains(&tile) {
                tiles.push(tile);
            }
        }
        if tiles.is_empty() {
            tiles.push((0, 0));
        }
        let most = (HIGHEST / tiles.len() as u32).clamp(1, WIDEST);
        let side = tiles.iter().filter_map(|t| pictures.get(t.0)).map(|i| i.w.max(i.h)).max().unwrap_or(16).min(most);
        let mut image = Image::new(side, side * tiles.len() as u32);
        for (n, (k, turned)) in tiles.iter().enumerate() {
            let Some(picture) = pictures.get(*k) else { continue };
            let mut tile = Image::new(side, side);
            tile.blit(picture, [0, 0, picture.w, picture.h], [0, 0, side, side], false);
            for y in 0..side {
                for x in 0..side {
                    let (a, b) = match turned {
                        90 => (side - 1 - y, x),
                        270 => (y, side - 1 - x),
                        _ => (x, y),
                    };
                    image.set(a, n as u32 * side + b, tile.get(x, y));
                }
            }
        }
        Sheet { image, tiles }
    }

    /// Whether anything on it is half seen through.
    fn clear(&self) -> bool {
        self.image.rgba.chunks_exact(4).any(|px| (26..230).contains(&px[3]))
    }

    fn tile(tex: &FaceTex) -> (usize, u16) {
        (tex.key, if matches!(tex.rotation, 90 | 270) { tex.rotation } else { 0 })
    }

    /// Where a face's picture is in the sheet, in sixteenths of one of its pictures: its upper left corner, and how far it goes.
    fn place(&self, tex: &FaceTex) -> ([f32; 2], [f32; 2]) {
        let [u1, v1, u2, v2] = tex.uv;
        let [a1, b1, a2, b2] = match tex.rotation {
            90 => [16.0 - v2, u1, 16.0 - v1, u2],
            180 => [u2, v2, u1, v1],
            270 => [v1, 16.0 - u2, v2, 16.0 - u1],
            _ => tex.uv,
        };
        let n = self.tiles.iter().position(|t| *t == Sheet::tile(tex)).unwrap_or(0) as f32;
        ([a1, n * 16.0 + b1], [a2 - a1, b2 - b1])
    }

    /// The boxes as Bedrock has them. East is west in them, as in the shape of a block; those of an entity (`alone`) are turned
    /// half round from there (`models`), and lie round the middle of the model.
    fn cubes(&self, parts: &[Part], alone: bool) -> Vec<Json> {
        let cube = |p: &Part| {
            let [f, t] = [p.from, p.to];
            let at = |a: [f32; 3], b: [f32; 3]| if alone { [a[0] - 8.0, a[1] - 8.0, 8.0 - b[2]] } else { [8.0 - b[0], a[1], a[2] - 8.0] }.map(round);
            let mut c = json!({
                "origin": (at(f, t)),
                "size": ([t[0] - f[0], t[1] - f[1], t[2] - f[2]].map(round)),
            });
            if let Some(([x, y, z], o)) = p.turned {
                c["pivot"] = json!(at(o, o));
                c["rotation"] = json!(if alone { [x, -y, -z] } else { [-x, -y, z] }.map(round));
            }
            let mut uv = Map::new();
            for (face, tex) in &p.faces {
                let (mut at, mut size) = self.place(tex);
                // (From above and below Bedrock lays those of a block the other way round.)
                if !alone && matches!(face, Face::Up | Face::Down) {
                    at = [at[0] + size[0], at[1] + size[1]];
                    size = size.map(|v| -v);
                }
                let side = if alone { face.bedrock() } else { face.java() };
                uv.insert(side.into(), json!({ "uv": at.map(round), "uv_size": size.map(round) }));
            }
            c["uv"] = Json::Object(uv);
            c
        };
        parts.iter().map(cube).collect()
    }

    /// The boxes in the bone that hangs on the hand or the head they are drawn on.
    fn geometry(&self, name: &str, parts: &[Part]) -> Json {
        let pivot = [0, 8, 0];
        let cubes = self.cubes(parts, false);
        json!({
            "format_version": "1.16.0",
            "minecraft:geometry": [{
                "description": {
                    "identifier": format!("geometry.{name}"),
                    "texture_width": 16,
                    "texture_height": 16 * self.tiles.len(),
                    "visible_bounds_width": 8,
                    "visible_bounds_height": 8,
                    "visible_bounds_offset": [0, 1, 0],
                },
                "bones": [
                    { "name": "held", "binding": "c.item_slot == 'head' ? 'head' : q.item_slot_to_bone_name(c.item_slot)", "pivot": pivot },
                    { "name": "held_x", "parent": "held", "pivot": pivot },
                    { "name": "held_y", "parent": "held_x", "pivot": pivot },
                    { "name": "held_z", "parent": "held_y", "pivot": pivot, "cubes": cubes },
                ],
            }],
        })
    }
}
