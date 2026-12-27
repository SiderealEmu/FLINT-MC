//! Kinds of animals that data packs bring (`cat_variant`, `wolf_variant` and so on), as players on Bedrock see them. Java's game takes
//! the pictures that such a kind names from the resource pack beside it. Bedrock's has a list of pictures for each animal, in Mojang's
//! own files: where a pack among the plugins has the pictures of a kind, that list goes on with them. The animal itself stays Bedrock's
//! own, with its body and all that it does, and is only told another number.

use super::item_looks::shape::{Files, full};
use super::java_pack::loose;
use super::pack_files::Extra;
use super::repaint;
use crate::skin::image::Image;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

struct Animal {
    /// In Java's list of kinds, and what Mojang's files call it.
    registry: &'static str,
    name: &'static str,
    /// How many Bedrock has of its own.
    usual: usize,
    /// They go by the climate, which is told apart from the number that all mobs can have.
    by_climate: bool,
    /// What a tame one wears: a picture of Java's, which is part of the tame one's on Bedrock.
    collar: Option<&'static str>,
}

const ANIMALS: [Animal; 6] = [
    Animal { registry: "cat_variant", name: "cat", usual: 11, by_climate: false, collar: Some("entity/cat/cat_collar") },
    Animal { registry: "wolf_variant", name: "wolf", usual: 9, by_climate: false, collar: Some("entity/wolf/wolf_collar") },
    Animal { registry: "frog_variant", name: "frog", usual: 3, by_climate: false, collar: None },
    Animal { registry: "pig_variant", name: "pig", usual: 3, by_climate: true, collar: None },
    Animal { registry: "cow_variant", name: "cow", usual: 3, by_climate: true, collar: None },
    Animal { registry: "chicken_variant", name: "chicken", usual: 3, by_climate: true, collar: None },
];

/// The most kinds of one animal: each is up to six pictures, which players download.
const MOST: usize = 128;
/// Bodies by climate, in Bedrock's order: temperate, warm, cold.
const MODELS: [&str; 3] = ["normal", "warm", "cold"];

/// What a Bedrock player is told of an animal of such a kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coat {
    /// Its `VARIANT`.
    pub number: i32,
    /// Whose body it has, of those that go by the climate.
    pub climate: i32,
}

/// All of them, by the list and the name (`cat_variant`, `cool:tiger`). A pack may also call them like the game's own (`minecraft:tiger`,
/// here without the namespace), or have another look for one of those.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coats(HashMap<(&'static str, &'static str), Coat>);

impl Coats {
    pub fn of(&self, registry: &'static str, name: &str) -> Option<Coat> {
        self.0.get(&(registry, name)).copied()
    }

    /// Whether there are any of this animal.
    pub fn any(&self, registry: &'static str) -> bool {
        self.0.keys().any(|(r, _)| *r == registry)
    }
}

/// What a kind of the mob's is to Bedrock players, if a pack has pictures of it.
pub fn of(registry: &'static str, name: &str) -> Option<Coat> {
    super::content::get()?.coats.of(registry, name)
}

/// The `VARIANT` of an animal that goes by the climate: 0 for the game's own. None if there are none but those.
pub fn number(registry: &'static str, name: Option<&str>) -> Option<i32> {
    let coats = &super::content::get()?.coats;
    coats.any(registry).then(|| name.and_then(|name| coats.of(registry, name)).map_or(0, |c| c.number))
}

/// A file of the game's by its path or name, if it can be had.
type Game<'a> = &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync);

/// Those that the data packs bring and `packs` has pictures of. What Bedrock's players need goes into `packs`.
pub fn make(packs: &mut Extra) -> Coats {
    let mut brought = Vec::new();
    // (Whoever has no such pictures at all is not asked for more.)
    if packs.java.keys().any(|path| path.contains("/textures/")) {
        for animal in &ANIMALS {
            let all = crate::data::java_registry(animal.registry).iter();
            brought.extend(all.filter_map(|id| {
                Some((animal.registry, *id, of_a_pack(animal.registry, id, &["asset_id", "baby_asset_id", "assets", "baby_assets", "model"])?))
            }));
        }
    }
    let pictures = |id: &str| crate::vanilla::client::find(id, true).ok().flatten();
    of_these(&brought, packs, &super::samples::game_file, &pictures)
}

/// What a data pack says of an entry of a registry, if that is not what the game itself says in these.
pub fn of_a_pack(registry: &str, id: &str, says: &[&str]) -> Option<Value> {
    let path = format!("{registry}/{id}");
    let packs = crate::data::start_files::get(&path)??;
    let games: Option<Value> = crate::vanilla::datapack().get(&path).and_then(|bytes| serde_json::from_slice(&bytes).ok());
    games.is_none_or(|games| says.iter().any(|key| games[*key] != packs[*key])).then_some(packs)
}

/// `theirs`: Mojang's files for Bedrock by their paths, `javas`: the pictures of Java's game by their names.
fn of_these(brought: &[(&str, &'static str, Value)], packs: &mut Extra, theirs: Game, javas: Game) -> Coats {
    let mut out = Coats::default();
    for animal in &ANIMALS {
        let mine: Vec<(&'static str, &Value)> =
            brought.iter().filter(|(registry, ..)| *registry == animal.registry).map(|(_, id, about)| (*id, about)).collect();
        if mine.is_empty() {
            continue;
        }
        let mut drawn = Vec::new();
        {
            let files = Files::of(&packs.java, javas);
            for (id, about) in mine {
                let Some(coat) = Drawn::read(animal, about, &files) else { continue };
                if drawn.len() == MOST {
                    log::warn!("Bedrock players see only {MOST} kinds of {}s from data packs in their own colours", animal.name);
                    break;
                }
                drawn.push((id, coat));
            }
        }
        if drawn.is_empty() {
            continue;
        }
        let Some(files) = lists(animal, &drawn, packs, theirs) else {
            log::warn!(
                "Bedrock players see kinds of {}s from data packs as one of the game's: Mojang's files of what they look like could not be had",
                animal.name
            );
            continue;
        };
        for (path, file) in files {
            packs.bedrock.insert(path, file.to_string().into_bytes());
        }
        for (k, (id, coat)) in drawn.into_iter().enumerate() {
            let number = if animal.by_climate { k + 1 } else { animal.usual + k };
            out.0.insert((animal.registry, id), Coat { number: number as i32, climate: coat.climate as i32 });
            for (which, image) in coat.pictures {
                packs.bedrock.insert(format!("{}.png", path(animal, k, which)), image.encode_png());
            }
        }
    }
    out
}

/// Which of an animal's pictures: of a young one, and of one that is tame or angry.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Which {
    baby: bool,
    mood: Mood,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Mood {
    Wild,
    Tame,
    Angry,
}

impl Which {
    /// Of a list in Mojang's files, by the name of its first picture (`Texture.baby_white_tame`).
    fn of(first: &str) -> Which {
        let mood = if first.contains("tame") {
            Mood::Tame
        } else if first.contains("angry") {
            Mood::Angry
        } else {
            Mood::Wild
        };
        Which { baby: first.contains("baby"), mood }
    }

    fn end(self) -> String {
        let mood = match self.mood {
            Mood::Wild => "",
            Mood::Tame => "_tame",
            Mood::Angry => "_angry",
        };
        format!("{mood}{}", if self.baby { "_baby" } else { "" })
    }
}

/// Where a picture lies in Bedrock's pack, without its ending.
fn path(animal: &Animal, k: usize, which: Which) -> String {
    format!("textures/entity/flint/{}_{k}{}", animal.name, which.end())
}

/// One kind, with those of its pictures that are not the game's own.
struct Drawn {
    climate: usize,
    pictures: BTreeMap<Which, Image>,
}

impl Drawn {
    /// None if nobody has the picture of a grown one.
    fn read(animal: &Animal, about: &Value, files: &Files) -> Option<Drawn> {
        let asset = |which: Which| {
            let of = |own: &str, young: &str| if which.baby { about[young].clone() } else { about[own].clone() };
            let mood = match which.mood {
                Mood::Wild => "wild",
                Mood::Tame => "tame",
                Mood::Angry => "angry",
            };
            // (Only wolves have a picture for each mood. A tame cat is a cat with a collar.)
            let found = if animal.name == "wolf" { of("assets", "baby_assets")[mood].clone() } else { of("asset_id", "baby_asset_id") };
            files.picture(&full(found.as_str()?))
        };
        let mut pictures = BTreeMap::new();
        for baby in [false, true] {
            for mood in [Mood::Wild, Mood::Tame, Mood::Angry] {
                let which = Which { baby, mood };
                let wanted = match mood {
                    Mood::Wild => true,
                    Mood::Tame => animal.collar.is_some(),
                    Mood::Angry => animal.name == "wolf",
                };
                let Some(mut image) = wanted.then(|| asset(which)).flatten() else { continue };
                if let (Mood::Tame, Some(collar)) = (mood, animal.collar) {
                    let collar = files.picture(&full(&format!("{collar}{}", if baby { "_baby" } else { "" })));
                    image = repaint::with_dyed(image, collar);
                }
                pictures.insert(which, image);
            }
        }
        let climate = MODELS.iter().position(|m| about["model"].as_str() == Some(m)).unwrap_or(0);
        pictures.contains_key(&Which { baby: false, mood: Mood::Wild }).then_some(Drawn { climate, pictures })
    }
}

/// Mojang's two files about what an animal looks like, with these in their lists.
fn lists(animal: &Animal, drawn: &[(&str, Drawn)], packs: &Extra, theirs: Game) -> Option<[(String, Value); 2]> {
    let name = animal.name;
    // (A pack for Bedrock may have changed them already.)
    let read = |path: &str| packs.bedrock.get(path).cloned().or_else(|| theirs(path)).and_then(|f| loose(&f));
    let at = format!("entity/{name}.entity.json");
    let mut entity = read(&at)?;
    let about = &mut entity["minecraft:client_entity"]["description"];
    let start = format!("controller.render.{name}");
    let its = about["render_controllers"].as_array_mut()?.iter_mut().find(|c| c.as_str().is_some_and(|c| c.starts_with(&start)))?;
    let called = its.as_str()?.to_string();
    let mut controllers = read(&format!("render_controllers/{}.render_controllers.json", called.strip_prefix("controller.render.")?))?;
    let mut controller = controllers["render_controllers"].get_mut(&called)?.take();
    let new = format!("controller.render.flint.{name}");
    *its = json!(new);

    let mut textures = Vec::new();
    for list in controller["arrays"]["textures"].as_object_mut()?.values_mut().filter_map(Value::as_array_mut) {
        let first = list.first()?.as_str()?.to_string();
        if list.len() != animal.usual {
            return None;
        }
        let which = Which::of(&first);
        for (k, (_, coat)) in drawn.iter().enumerate() {
            if coat.pictures.contains_key(&which) {
                let key = format!("flint_{k}{}", which.end());
                list.push(json!(format!("Texture.{key}")));
                textures.push((key, path(animal, k, which)));
            } else {
                list.push(json!(first));
            }
        }
    }
    if animal.by_climate {
        // (Their bodies are in a list as well, if they have more than one.)
        for list in controller["arrays"]["geometries"].as_object_mut().into_iter().flat_map(|a| a.values_mut()).filter_map(Value::as_array_mut) {
            let bodies = list.clone();
            list.extend(drawn.iter().filter_map(|(_, coat)| bodies.get(coat.climate).cloned()));
        }
        about["scripts"]["pre_animation"].as_array_mut()?.push(json!(format!("v.index = query.variant > 0 ? {} + query.variant : v.index;", animal.usual - 1)));
    }
    let known = about["textures"].as_object_mut()?;
    known.extend(textures.into_iter().map(|(key, path)| (key, json!(path))));
    let file = json!({ "format_version": controllers["format_version"], "render_controllers": { new: controller } });
    Some([(at, entity), (format!("render_controllers/flint_{name}.render_controllers.json"), file)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(shade: u8) -> Vec<u8> {
        let mut i = Image::new(16, 16);
        (2..14).for_each(|x| (2..14).for_each(|y| i.set(x, y, [shade, shade, shade, 255])));
        i.encode_png()
    }

    /// Files such as Mojang's, as far as they are looked at.
    fn theirs(path: &str) -> Option<Vec<u8>> {
        let lists = |names: &[(&str, &str, usize)]| {
            let list = |(name, first, n): &(&str, &str, usize)| {
                let more = (1..*n).map(|k| format!("Texture.{k}"));
                (format!("Array.{name}"), Value::from([format!("Texture.{first}")].into_iter().chain(more).collect::<Vec<_>>()))
            };
            Value::Object(names.iter().map(list).collect())
        };
        let entity = |name: &str, controllers: Value, scripts: Value| {
            json!({ "format_version": "1.8.0", "minecraft:client_entity": { "description": { "identifier": format!("minecraft:{name}"),
                "textures": { "default": "textures/entity/x" }, "render_controllers": controllers, "scripts": scripts } } })
        };
        let controller = |name: &str, arrays: Value| json!({ "format_version": "1.8.0", "render_controllers": { name: { "arrays": arrays, "geometry": "Geometry.default" } } });
        let file = match path {
            "entity/cat.entity.json" => entity("cat", json!(["controller.render.cat.v2"]), json!({})),
            "render_controllers/cat.v2.render_controllers.json" => {
                let textures =
                    lists(&[("skins", "white", 11), ("baby_skins", "baby_white", 11), ("tame", "white_tame", 11), ("baby_tame", "baby_white_tame", 11)]);
                controller("controller.render.cat.v2", json!({ "textures": textures }))
            }
            "entity/cow.entity.json" => {
                entity("cow", json!(["controller.render.saddle", "controller.render.cow.v3"]), json!({ "pre_animation": ["v.index = 0;"] }))
            }
            "render_controllers/cow.v3.render_controllers.json" => {
                let textures = lists(&[("textures", "default", 3), ("baby_textures", "baby_default", 3)]);
                let bodies = json!({ "Array.geos": ["Geometry.default", "Geometry.warm", "Geometry.cold"] });
                controller("controller.render.cow.v3", json!({ "textures": textures, "geometries": bodies }))
            }
            _ => return None,
        };
        // (Which have remarks in them.)
        Some(format!("// Theirs\n{file}").into_bytes())
    }

    #[test]
    fn mojangs_lists_go_on_with_those_of_a_pack() {
        let java = ["cat/tiger", "cat/tiger_baby", "cat/lion", "cow/moss"].map(|name| (format!("assets/cool/textures/entity/{name}.png"), png(90)));
        let mut packs = Extra { java: java.into_iter().collect(), ..Default::default() };
        let cat = |name: &str| json!({ "asset_id": format!("cool:entity/cat/{name}"), "baby_asset_id": format!("cool:entity/cat/{name}_baby"), "spawn_conditions": [] });
        let brought = [
            ("cat_variant", "cool:ghost", cat("ghost")),
            ("cat_variant", "cool:lion", cat("lion")),
            ("cat_variant", "cool:tiger", cat("tiger")),
            ("cow_variant", "cool:moss", json!({ "asset_id": "cool:entity/cow/moss", "baby_asset_id": "cool:entity/cow/none", "model": "cold" })),
            ("frog_variant", "cool:blue", json!({ "asset_id": "cool:entity/cat/lion" })),
        ];
        let collar = |id: &str| {
            (id == "entity/cat/cat_collar").then(|| {
                let mut i = Image::new(16, 16);
                i.set(5, 5, [200, 200, 200, 255]);
                i.encode_png()
            })
        };
        let coats = of_these(&brought, &mut packs, &theirs, &collar);
        // Of the ghost there is no picture, and of frogs none of Mojang's files.
        assert_eq!(coats.of("cat_variant", "cool:lion"), Some(Coat { number: 11, climate: 0 }));
        assert_eq!(coats.of("cat_variant", "cool:tiger"), Some(Coat { number: 12, climate: 0 }));
        assert_eq!(coats.of("cow_variant", "cool:moss"), Some(Coat { number: 1, climate: 2 }));
        assert!(["cool:ghost", "white"].iter().all(|n| coats.of("cat_variant", n).is_none()) && !coats.any("frog_variant"));

        let read = |path: &str| serde_json::from_slice::<Value>(&packs.bedrock[path]).unwrap();
        let list = |of: &Value, name: &str, k: usize| of["arrays"]["textures"][name][k].as_str().unwrap().to_string();
        let cats = read("render_controllers/flint_cat.render_controllers.json")["render_controllers"]["controller.render.flint.cat"].clone();
        assert_eq!([list(&cats, "Array.skins", 11), list(&cats, "Array.tame", 12)], ["Texture.flint_0", "Texture.flint_1_tame"]);
        // The lion has no young ones, which look like the first of the game's then.
        assert_eq!([list(&cats, "Array.baby_skins", 11), list(&cats, "Array.baby_tame", 12)], ["Texture.baby_white", "Texture.flint_1_tame_baby"]);
        let entity = read("entity/cat.entity.json")["minecraft:client_entity"]["description"].clone();
        assert_eq!(entity["render_controllers"], json!(["controller.render.flint.cat"]));
        assert_eq!(
            (&entity["textures"]["default"], &entity["textures"]["flint_1_tame"]),
            (&json!("textures/entity/x"), &json!("textures/entity/flint/cat_1_tame"))
        );
        // Every picture that is named is there, and a tame cat's collar can be told from the cat.
        for path in entity["textures"].as_object().unwrap().values().filter_map(Value::as_str).filter(|p| p.contains("/flint/")) {
            assert!(packs.bedrock.contains_key(&format!("{path}.png")), "{path}");
        }
        let tame = Image::decode_png(&packs.bedrock["textures/entity/flint/cat_1_tame.png"]).unwrap();
        assert_eq!((tame.get(5, 5), tame.get(8, 8)[3] < 10, tame.get(0, 0)[3]), ([200, 200, 200, 255], true, 0));

        let cows = read("render_controllers/flint_cow.render_controllers.json")["render_controllers"]["controller.render.flint.cow"].clone();
        assert_eq!((list(&cows, "Array.textures", 3), list(&cows, "Array.baby_textures", 3)), ("Texture.flint_0".into(), "Texture.baby_default".into()));
        assert_eq!(cows["arrays"]["geometries"]["Array.geos"][3], "Geometry.cold");
        let entity = read("entity/cow.entity.json")["minecraft:client_entity"]["description"].clone();
        assert_eq!(entity["render_controllers"], json!(["controller.render.saddle", "controller.render.flint.cow"]));
        assert_eq!(entity["scripts"]["pre_animation"][1], "v.index = query.variant > 0 ? 2 + query.variant : v.index;");
    }
}
